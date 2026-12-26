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

pub fn running() -> bool {
    // SYNCHRONIZE access is enough for a non-elevated status check.
    Handle::new(unsafe { OpenEventW(0x100000, 0, wide(READY).as_ptr()) })
        .is_ok_and(|h| h.signaled())
}
pub fn owns_offset() -> bool {
    Handle::event(OWNED).is_ok_and(|h| h.signaled())
}
pub fn supports_v15() -> bool {
    running()
        && Handle::new(unsafe { OpenEventW(0x100000, 0, wide(V15).as_ptr()) })
            .is_ok_and(|h| h.signaled())
}
pub fn mark_offset(value: bool) -> AppResult<()> {
    Handle::event(OWNED)?.signal(value)
}

pub fn ensure() -> AppResult<()> {
    if running() {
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
            } else {
                hardware::Session::open()?.mode()?;
            }
            ensure()?;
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

pub fn worker() -> AppResult<()> {
    let _unique = Lock::acquire(r"Local\NitroSenseCLI.Native.Worker", 2500)?;
    let ready = Handle::event(READY)?;
    let stop = Handle::event(STOP)?;
    stop.signal(false)?;
    let _owned = Handle::event(OWNED)?;
    let v15 = Handle::event(V15)?;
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
    let mut source = hardware::supply()?;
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
        ready.signal(true)?;
        loop {
            let event = unsafe { WaitForMultipleObjects(3, events.as_ptr(), 0, u32::MAX) };
            if event == 0 {
                if owns_offset() {
                    let result = hardware::Session::reset_managed();
                    if let Err(e) = result {
                        persist::log_event(&format!("GPU reset failed: {e}"));
                        stop.signal(false)?;
                        continue;
                    }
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
            if event == 1
                && next.as_ref().is_ok_and(|v| *v == source)
                && !(source == "battery" && owns_offset())
            {
                continue;
            }
            if let Ok(value) = &next {
                source = *value
            }
            if owns_offset() && ((basic && event == 2) || next.as_deref() != Ok("ac")) {
                if let Err(e) = hardware::Session::reset_managed() {
                    persist::log_event(&format!("GPU recovery failed: {e}"));
                    continue;
                }
                persist::log_event("Performance cleared.");
            }
            if basic {
                // Never reapply clocks or preferences on experimental platforms.
                continue;
            }
            let result = persist::transition();
            persist::log_event(&result.unwrap_or_else(|e| format!("Failed: {e}")));
        }
    })();
    unsafe {
        PowerSettingUnregisterNotification(reg);
        PowerUnregisterSuspendResumeNotification(wake_reg);
    }
    v15.signal(false)?;
    ready.signal(false)?;
    result
}
