//! NVML is optional for telemetry. Only the verified P0 graphics delta can be written.
use crate::control::AppResult;
use std::{mem, ptr::null_mut};
use winapi::{shared::minwindef::HMODULE, um::libloaderapi::*};

#[repr(C)]
#[derive(Default)]
struct Pci {
    legacy: [u8; 16],
    domain: u32,
    bus: u32,
    device: u32,
    id: u32,
    subsystem: u32,
    bus_id: [u8; 32],
}
#[repr(C)]
#[derive(Default)]
struct Offset {
    version: u32,
    domain: u32,
    state: u32,
    mhz: i32,
    min: i32,
    max: i32,
}
type Device = *mut winapi::ctypes::c_void;
type Clock = unsafe extern "C" fn(Device, *mut Offset) -> i32;
type Init = unsafe extern "C" fn() -> i32;
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
pub struct Gpu {
    _library: Library,
    device: Device,
    shutdown: Init,
    read: Clock,
    write: Clock,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
        }
    }
}
fn check(status: i32) -> AppResult<()> {
    match status {
        0 => Ok(()),
        4 => Err("NVIDIA denied access. Use an administrator terminal.".into()),
        _ => Err(format!("NVML error {status}. Check the NVIDIA driver.")),
    }
}

impl Gpu {
    pub fn open(profile: &super::model::Profile) -> AppResult<Self> {
        unsafe {
            let name: Vec<_> = "nvml.dll\0".encode_utf16().collect();
            let handle = LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if handle.is_null() {
                return Err("NVIDIA NVML is unavailable.".into());
            }
            let library = Library(handle);
            // All function pointers stay within the lifetime of the system DLL.
            macro_rules! load {
                ($symbol:literal, $ty:ty) => {{
                    let ptr = GetProcAddress(handle, concat!($symbol, "\0").as_ptr() as _);
                    if ptr.is_null() {
                        return Err(concat!("NVIDIA driver missing ", $symbol).into());
                    }
                    mem::transmute::<winapi::shared::minwindef::FARPROC, $ty>(ptr)
                }};
            }
            let init = load!("nvmlInit_v2", Init);
            let count = load!(
                "nvmlDeviceGetCount_v2",
                unsafe extern "C" fn(*mut u32) -> i32
            );
            let get = load!(
                "nvmlDeviceGetHandleByIndex_v2",
                unsafe extern "C" fn(u32, *mut Device) -> i32
            );
            let pci = load!(
                "nvmlDeviceGetPciInfo_v3",
                unsafe extern "C" fn(Device, *mut Pci) -> i32
            );
            let shutdown = load!("nvmlShutdown", Init);
            let read = load!("nvmlDeviceGetClockOffsets", Clock);
            let write = load!("nvmlDeviceSetClockOffsets", Clock);
            check(init())?;
            let mut gpu = Self {
                _library: library,
                device: null_mut(),
                shutdown,
                read,
                write,
            };
            let mut n = 0;
            check(count(&mut n))?;
            if n != 1 {
                return Err("Expected a single NVIDIA GPU.".into());
            }
            check(get(0, &mut gpu.device))?;
            let mut info = Pci::default();
            check(pci(gpu.device, &mut info))?;
            if (info.id, info.subsystem) != profile.gpu {
                return Err(format!(
                    "Unverified NVIDIA GPU {:08X}/{:08X}.",
                    info.id, info.subsystem
                ));
            }
            Ok(gpu)
        }
    }
    fn offset(&self) -> AppResult<Offset> {
        let mut p = Offset {
            version: (1 << 24) | mem::size_of::<Offset>() as u32,
            ..Default::default()
        };
        unsafe {
            check((self.read)(self.device, &mut p))?;
        }
        if p.domain != 0 || p.state != 0 {
            return Err("Unexpected NVIDIA clock domain.".into());
        }
        Ok(p)
    }
    pub fn mhz(&self) -> AppResult<i64> {
        Ok(self.offset()?.mhz as i64)
    }
    pub fn performance(&self, enable: bool) -> AppResult<()> {
        let mut p = self.offset()?;
        let target = if enable { 100 } else { 0 };
        if p.mhz == target {
            return Ok(());
        }
        if p.mhz != 100 - target || !(p.min..=p.max).contains(&target) {
            return Err("Unexpected GPU offset or driver limits. No GPU change made.".into());
        }
        p.mhz = target;
        unsafe {
            check((self.write)(self.device, &mut p))?;
        }
        if self.offset()?.mhz != target {
            return Err("GPU P0 offset not confirmed.".into());
        }
        Ok(())
    }
}
