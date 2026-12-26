//! One helper per interactive session. Windows notifies it on AC/DC and resume.
//! Callbacks only wake the worker. Firmware operations run serially on its COM thread.
use crate::{control::AppResult, hardware, persist};
use serde_json::{json, Value};
use std::{os::windows::ffi::OsStrExt, ptr::null_mut, thread, time::Duration};
use winapi::{
    shared::guiddef::GUID,
    um::{
        handleapi::CloseHandle,
        processthreadsapi::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW},
        synchapi::*,
        winnt::HANDLE,
    },
};

const POWER_SOURCE: GUID = GUID {
    Data1: 0x5d3e9a59,
    Data2: 0xe9d5,
    Data3: 0x4b00,
    Data4: [0xa6, 0xbd, 0xff, 0x34, 0xff, 0x51, 0x65, 0x48],
};
const CALLBACK: u32 = 2;
const READY: &str = r"Local\NitroSenseCLI.Native.Ready";
const STOP: &str = r"Local\NitroSenseCLI.Native.Stop";
const OWNED: &str = r"Local\NitroSenseCLI.Native.P0";
const V15: &str = r"Local\NitroSenseCLI.Native.V15.P0Memory";
const RESTORE: &str = r"Local\NitroSenseCLI.Native.V15.Restore";
const BUSY: &str = r"Local\NitroSenseCLI.Native.Hardware";

#[repr(C)]
struct Subscription {
    callback: extern "system" fn(HANDLE, u32, HANDLE) -> u32,
    context: HANDLE,
}
#[cfg_attr(target_env = "gnu", link(name = "winapi_powrprof"))]
#[cfg_attr(not(target_env = "gnu"), link(name = "powrprof"))]
extern "system" {
    fn PowerSettingRegisterNotification(
        setting: *const GUID,
        flags: u32,
        recipient: *const Subscription,
        out: *mut HANDLE,
    ) -> u32;
    fn PowerSettingUnregisterNotification(handle: HANDLE) -> u32;
    fn PowerRegisterSuspendResumeNotification(
        flags: u32,
        recipient: *const Subscription,
        out: *mut HANDLE,
    ) -> u32;
    fn PowerUnregisterSuspendResumeNotification(handle: HANDLE) -> u32;
}
extern "system" fn notify(event: HANDLE, kind: u32, _data: HANDLE) -> u32 {
    // PBT_POWERSETTINGCHANGE or PBT_APMRESUMEAUTOMATIC.
    if matches!(kind, 0x8013 | 0x12) {
        unsafe {
            SetEvent(event);
        }
    }
    0
}

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}
fn error() -> String {
    format!("Power monitor: {}", std::io::Error::last_os_error())
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Handle {
    fn new(h: HANDLE) -> AppResult<Self> {
        if h.is_null() {
            Err(error())
        } else {
            Ok(Self(h))
        }
    }
    fn event(name: &str) -> AppResult<Self> {
        let key = wide(name);
        let ptr = if name.is_empty() {
            std::ptr::null()
        } else {
            key.as_ptr()
        };
        Self::new(unsafe { CreateEventW(null_mut(), (!name.is_empty()) as i32, 0, ptr) })
    }
    fn signal(&self, on: bool) -> AppResult<()> {
        let result = unsafe {
            if on {
                SetEvent(self.0)
            } else {
                ResetEvent(self.0)
            }
        };
        if result == 0 {
            Err(error())
        } else {
            Ok(())
        }
    }
    fn signaled(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == 0 }
    }
}

pub struct Lock(Handle);
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0 .0);
        }
    }
}
impl Lock {
    fn acquire(name: &str, ms: u32) -> AppResult<Self> {
        let h = Handle::new(unsafe { CreateMutexW(null_mut(), 0, wide(name).as_ptr()) })?;
        match unsafe { WaitForSingleObject(h.0, ms) } {
            0 | 128 => Ok(Self(h)),
            258 => Err("Hardware busy. Try again.".into()),
            _ => Err(error()),
        }
    }
    pub fn hardware() -> AppResult<Self> {
        Self::acquire(BUSY, 20000)
    }
}

fn active(name: &str) -> bool {
    // SYNCHRONIZE access is enough for a non-elevated status check.
    Handle::new(unsafe { OpenEventW(0x100000, 0, wide(name).as_ptr()) }).is_ok_and(|h| h.signaled())
}
pub fn running() -> bool {
    active(READY)
}
pub fn owns_offset() -> bool {
    active(OWNED)
}
pub fn supports_v15() -> bool {
    supports(V15)
}
fn supports(name: &str) -> bool {
    running() && !active(STOP) && active(name)
}
pub fn ensure_v15() -> AppResult<()> {
    ensure()?;
    if !supports(RESTORE) {
        return Err("Stop the older power monitor with 'nitrosense power stop' and retry.".into());
    }
    Ok(())
}
pub fn mark_offset(value: bool) -> AppResult<()> {
    // Never create a temporary ownership marker when the worker is gone.
    Handle::new(unsafe { OpenEventW(0x0002, 0, wide(OWNED).as_ptr()) })?.signal(value)
}

pub fn ensure() -> AppResult<()> {
    if running() {
        if active(STOP) {
            return Err("Power monitor is stopping. Try again.".into());
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Do not inherit redirected pipes: a shell capturing JSON must see EOF as
    // soon as the command exits, even though the monitor remains alive.
    let application: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut args = wide("nitrosense.exe --power-worker");
    let process = unsafe {
        let mut startup: STARTUPINFOW = std::mem::zeroed();
        startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut child: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(
            application.as_ptr(),
            args.as_mut_ptr(),
            null_mut(),
            null_mut(),
            0,
            0x08000000,
            null_mut(),
            std::ptr::null(),
            &mut startup,
            &mut child,
        ) == 0
        {
            return Err(error());
        }
        CloseHandle(child.hThread);
        Handle(child.hProcess)
    };
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(50));
        if running() {
            return Ok(());
        }
        if process.signaled() {
            break;
        }
    }
    Err(
        "Cannot start the Windows power monitor. Run 'nitrosense power start' as administrator."
            .into(),
    )
}

pub fn command(op: &str) -> AppResult<Value> {
    match op {
        "start" => {
            if hardware::model::basic_model().is_some() {
                hardware::v15::check()?;
                ensure_v15()?;
            } else {
                hardware::Session::open()?.mode()?;
                ensure()?;
            }
        }
        "stop" if running() => {
            let stop = Handle::event(STOP)?;
            stop.signal(true)?;
            for _ in 0..200 {
                if !running() {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            if running() {
                return Err("Power monitor still active. Check GPU and try again.".into());
            }
        }
        "status" | "stop" => (),
        _ => return Err("Unknown power operation.".into()),
    }
    let active = running();
    let last = persist::last_event().unwrap_or_default();
    Ok(
        json!({"running":active,"last":last,"message":format!("Power monitor: {}{}",
        if active{"running"}else{"stopped"}, if last.is_empty(){String::new()}else{format!("\nLast event: {last}")})}),
    )
}

// Clear managed offsets before any inventory reads on AC loss or resume.
// A failed reset must never be followed by another Performance request.
fn on_change(
    source: &mut Option<&'static str>,
    next: AppResult<&'static str>,
    resume: bool,
    owned: bool,
    reset: impl FnOnce() -> AppResult<()>,
    restore: impl FnOnce(&str) -> AppResult<String>,
) -> Option<AppResult<String>> {
    let current = next.as_ref().ok().copied();
    if !resume && current.is_some() && *source == current && !(current == Some("battery") && owned)
    {
        return None;
    }
    *source = current;
    if owned && (resume || current != Some("ac")) {
        if let Err(e) = reset() {
            return Some(Err(format!("GPU recovery failed: {e}")));
        }
    }
    Some(next.and_then(restore))
}

// A mode writer holds the hardware mutex from preflight through readback.
// Check ownership *after* that writer finishes and retire READY before unlock.
fn retire(
    ready: &Handle,
    owned: &Handle,
    acquire: impl FnOnce() -> AppResult<Lock>,
    clear: impl FnOnce(Lock) -> AppResult<Lock>,
) -> AppResult<()> {
    let lock = acquire()?;
    let _lock = if owned.signaled() { clear(lock)? } else { lock };
    if owned.signaled() {
        return Err("GPU reset not confirmed. Monitor remains active.".into());
    }
    ready.signal(false)
}

pub fn worker() -> AppResult<()> {
    let _unique = Lock::acquire(r"Local\NitroSenseCLI.Native.Worker", 2500)?;
    let ready = Handle::event(READY)?;
    let stop = Handle::event(STOP)?;
    stop.signal(false)?;
    let owned = Handle::event(OWNED)?;
    let v15 = Handle::event(V15)?;
    let restore = Handle::event(RESTORE)?;
    let basic = hardware::model::basic_model().is_some();
    let change = Handle::event("")?;
    let resume = Handle::event("")?;
    let ac = Subscription {
        callback: notify,
        context: change.0,
    };
    let wake = Subscription {
        callback: notify,
        context: resume.0,
    };
    let mut source = Some(hardware::supply()?);
    let (mut reg, mut wake_reg) = (null_mut(), null_mut());
    unsafe {
        let rc = PowerSettingRegisterNotification(&POWER_SOURCE, CALLBACK, &ac, &mut reg);
        if rc != 0 {
            return Err(format!("AC/DC notification error {rc}"));
        }
        let rc = PowerRegisterSuspendResumeNotification(CALLBACK, &wake, &mut wake_reg);
        if rc != 0 {
            PowerSettingUnregisterNotification(reg);
            return Err(format!("Resume notification error {rc}"));
        }
    }
    let events = [stop.0, change.0, resume.0];
    let result = (|| {
        v15.signal(true)?;
        restore.signal(basic)?;
        ready.signal(true)?;
        loop {
            let event = unsafe { WaitForMultipleObjects(3, events.as_ptr(), 0, u32::MAX) };
            if event == 0 {
                if let Err(e) = retire(
                    &ready,
                    &owned,
                    Lock::hardware,
                    hardware::Session::reset_locked,
                ) {
                    persist::log_event(&format!("Power monitor stop failed: {e}"));
                    stop.signal(false)?;
                    continue;
                }
                return Ok(());
            }
            if event > 2 {
                return Err(error());
            }
            if event == 2 {
                thread::sleep(Duration::from_secs(2));
            }
            let next = hardware::supply().or_else(|_| {
                thread::sleep(Duration::from_millis(500));
                hardware::supply()
            });
            if let Some(result) = on_change(
                &mut source,
                next,
                event == 2,
                owned.signaled(),
                hardware::Session::reset_managed,
                |supply| {
                    if basic {
                        persist::basic_transition(supply)
                    } else {
                        persist::transition(supply)
                    }
                },
            ) {
                persist::log_event(&result.unwrap_or_else(|e| format!("Failed: {e}")));
            }
        }
    })();
    unsafe {
        PowerSettingUnregisterNotification(reg);
        PowerUnregisterSuspendResumeNotification(wake_reg);
    }
    ready.signal(false)?;
    restore.signal(false)?;
    v15.signal(false)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn stop_observes_ownership_acquired_during_a_write_and_keeps_failed_resets_alive() {
        let name = format!(r"Local\NitroSenseCLI.Test.{}", std::process::id());
        let ready = Handle::event(&format!("{name}.ready")).unwrap();
        let owned = Handle::event(&format!("{name}.owned")).unwrap();
        ready.signal(true).unwrap();
        // Model the writer setting OWNED while stop waits for the mutex.
        let acquire = || Lock::acquire(&name, 100);
        assert!(retire(
            &ready,
            &owned,
            || {
                owned.signal(true)?;
                acquire()
            },
            |_| Err("GPU unavailable".into())
        )
        .is_err());
        assert!(ready.signaled() && owned.signaled());
        assert!(retire(&ready, &owned, acquire, Ok).is_err());
        assert!(ready.signaled());
        retire(&ready, &owned, acquire, |lock| {
            owned.signal(false)?;
            Ok(lock)
        })
        .unwrap();
        assert!(!ready.signaled() && !owned.signaled());
    }

    #[test]
    fn unplug_replug_and_resume_clear_clocks_before_restore() {
        let mut source = Some("ac");
        let cleared = Cell::new(false);
        for (next, resume, owned, needs_reset) in [
            ("battery", false, true, true),
            ("ac", false, false, false),
            ("ac", true, true, true),
        ] {
            cleared.set(false);
            let result = on_change(
                &mut source,
                Ok(next),
                resume,
                owned,
                || {
                    cleared.set(true);
                    Ok(())
                },
                |power| {
                    assert_eq!(cleared.get(), needs_reset);
                    Ok(power.to_owned())
                },
            );
            assert_eq!(result.unwrap().unwrap(), next);
            assert!(on_change(
                &mut source,
                Ok(next),
                false,
                false,
                || panic!(),
                |_| panic!()
            )
            .is_none());
        }
    }

    #[test]
    fn recovery_failure_or_unknown_supply_blocks_restore() {
        let mut source = Some("ac");
        assert!(on_change(
            &mut source,
            Ok("battery"),
            false,
            true,
            || Err("reset failed".into()),
            |_| panic!()
        )
        .unwrap()
        .is_err());
        let cleared = Cell::new(false);
        assert!(on_change(
            &mut source,
            Err("unknown".into()),
            false,
            true,
            || {
                cleared.set(true);
                Ok(())
            },
            |_| panic!()
        )
        .unwrap()
        .is_err());
        assert!(cleared.get());
        assert_eq!(source, None);
        assert!(on_change(
            &mut source,
            Ok("battery"),
            false,
            false,
            || panic!(),
            |_| Ok("restored".into())
        )
        .unwrap()
        .is_ok());
    }
}
