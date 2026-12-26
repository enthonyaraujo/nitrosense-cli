//! NVML is optional for telemetry. Use only the Acer targets matched against NVML PCI identity.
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
    pub(super) pci: String,
    _library: Library,
    device: Device,
    shutdown: Init,
    read: Clock,
    write: Clock,
    memory: i32,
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
    pub fn open(model: &str) -> AppResult<Self> {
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
                pci: String::new(),
                _library: library,
                device: null_mut(),
                shutdown,
                read,
                write,
                memory: 0,
            };
            let mut n = 0;
            check(count(&mut n))?;
            if n != 1 {
                return Err("Expected a single NVIDIA GPU.".into());
            }
            check(get(0, &mut gpu.device))?;
            let mut info = Pci::default();
            check(pci(gpu.device, &mut info))?;
            let pci = format!(
                r"PCI\VEN_{:04X}&DEV_{:04X}&SUBSYS_{:08X}",
                info.id & 0xffff,
                info.id >> 16,
                info.subsystem
            );
            gpu.memory = super::model::memory_target(model, &pci)
                .ok_or_else(|| format!("No Acer clock profile for {model} / {pci}."))?;
            gpu.pci = pci;
            Ok(gpu)
        }
    }

    pub fn sample(&self) -> AppResult<crate::control::Clocks> {
        sample(self, self.memory)
    }
    pub fn preflight(&self) -> AppResult<()> {
        preflight(self, self.memory)
    }
    pub fn performance(&self, enable: bool) -> AppResult<()> {
        adjust(self, self.memory, enable, || {
            super::supply().is_ok_and(|s| s == "ac") && crate::power::supports_v15()
        })
    }
}

const GRAPHICS: u32 = 0;
const MEMORY: u32 = 2;

trait ClockIo {
    fn offset(&self, domain: u32) -> AppResult<Offset>;
    fn write_offset(&self, p: Offset) -> AppResult<()>;
}

impl ClockIo for Gpu {
    fn offset(&self, domain: u32) -> AppResult<Offset> {
        let mut p = Offset {
            version: (1 << 24) | mem::size_of::<Offset>() as u32,
            domain,
            ..Default::default()
        };
        unsafe {
            check((self.read)(self.device, &mut p))?;
        }
        if p.domain != domain || p.state != 0 {
            return Err("Unexpected NVIDIA clock domain or P-state.".into());
        }
        Ok(p)
    }
    fn write_offset(&self, mut p: Offset) -> AppResult<()> {
        unsafe { check((self.write)(self.device, &mut p)) }
    }
}

fn sample(io: &impl ClockIo, memory: i32) -> AppResult<crate::control::Clocks> {
    let core = io.offset(GRAPHICS)?.mhz;
    let ram = io.offset(MEMORY).map(|p| p.mhz);
    let measured = if memory == 0 { ram.ok() } else { Some(ram?) };
    Ok(crate::control::Clocks {
        core,
        memory: measured,
        target: memory,
    })
}

fn preflight(io: &impl ClockIo, memory: i32) -> AppResult<()> {
    if memory == 0 && io.offset(MEMORY).is_ok_and(|p| p.mhz != 0) {
        return Err("An external VRAM offset is active. No change made.".into());
    }
    for (domain, target) in [(GRAPHICS, 100), (MEMORY, memory)] {
        if target == 0 {
            continue;
        }
        let p = io.offset(domain)?;
        if p.min > 0 || p.max < target || (p.mhz != 0 && p.mhz != target) {
            return Err(format!(
                "P0 domain {domain}: conflicting offset or driver limits."
            ));
        }
    }
    Ok(())
}

// On reset, try both domains even if one is inaccessible. Never replace a
// foreign value. A zero RAM target means leave memory entirely untouched.
fn adjust(io: &impl ClockIo, memory: i32, enable: bool, ready: impl Fn() -> bool) -> AppResult<()> {
    let mut domains = [(GRAPHICS, 100), (MEMORY, memory)];
    if enable {
        preflight(io, memory)?;
    } else {
        domains.reverse();
    }
    let mut errors = vec![];
    for (domain, delta) in domains {
        if delta == 0 {
            continue;
        }
        let result = (|| -> AppResult<()> {
            let mut p = io.offset(domain)?;
            let wanted = if enable { delta } else { 0 };
            if p.mhz == wanted {
                return Ok(());
            }
            if p.mhz != delta - wanted || !(p.min..=p.max).contains(&wanted) {
                return Err(format!(
                    "P0 domain {domain} changed externally or outside driver limits."
                ));
            }
            if enable && !ready() {
                return Err("Lost AC power or monitor during GPU adjustment.".into());
            }
            p.mhz = wanted;
            io.write_offset(p)?;
            if io.offset(domain)?.mhz != wanted {
                return Err(format!("P0 domain {domain} readback failed."));
            }
            Ok(())
        })();
        if let Err(e) = result {
            if enable {
                return match adjust(io, memory, false, ready) {
                    Ok(()) => Err(e),
                    Err(reset) => Err(format!("{e} Reset: {reset}")),
                };
            }
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Driver {
        core: Cell<i32>,
        ram: Cell<i32>,
        writes: RefCell<Vec<(u32, i32)>>,
        no_ram: bool,
        fail_ram: bool,
        ram_limit: Option<i32>,
        ignore_ram: bool,
    }
    impl ClockIo for Driver {
        fn offset(&self, domain: u32) -> AppResult<Offset> {
            let (mhz, max) = match domain {
                GRAPHICS => (self.core.get(), 150),
                MEMORY if self.no_ram => return Err("no memory control".into()),
                MEMORY => (self.ram.get(), self.ram_limit.unwrap_or(400)),
                _ => panic!("unexpected domain"),
            };
            Ok(Offset {
                domain,
                mhz,
                min: -500,
                max,
                ..Default::default()
            })
        }
        fn write_offset(&self, p: Offset) -> AppResult<()> {
            assert_eq!(p.state, 0);
            self.writes.borrow_mut().push((p.domain, p.mhz));
            match p.domain {
                GRAPHICS => self.core.set(p.mhz),
                MEMORY if self.fail_ram => return Err("memory write failed".into()),
                MEMORY if self.ignore_ram => (),
                MEMORY => self.ram.set(p.mhz),
                _ => panic!(),
            }
            Ok(())
        }
    }

    #[test]
    fn official_pair_is_absolute_and_reset_is_reversed() {
        let io = Driver::default();
        for _ in 0..2 {
            adjust(&io, 200, true, || true).unwrap();
        }
        assert!(sample(&io, 200).unwrap().matches(true));
        adjust(&io, 200, false, || false).unwrap();
        assert_eq!(*io.writes.borrow(), [(0, 100), (2, 200), (2, 0), (0, 0)]);
        assert!(sample(&io, 200).unwrap().matches(false));
    }

    #[test]
    fn zero_memory_target_never_writes_memory() {
        let io = Driver {
            no_ram: true,
            ..Default::default()
        };
        adjust(&io, 0, true, || true).unwrap();
        assert!(sample(&io, 0).unwrap().matches(true));
        adjust(&io, 0, false, || false).unwrap();
        assert_eq!(*io.writes.borrow(), [(0, 100), (0, 0)]);
    }

    #[test]
    fn refusal_before_any_writes_for_missing_conflicting_or_limited_memory() {
        for io in [
            Driver {
                no_ram: true,
                ..Default::default()
            },
            Driver {
                ram_limit: Some(199),
                ..Default::default()
            },
            Driver {
                ram: Cell::new(80),
                ..Default::default()
            },
        ] {
            assert!(adjust(&io, 200, true, || true).is_err());
            assert!(io.writes.borrow().is_empty());
        }
    }

    #[test]
    fn partial_failure_or_unplug_rolls_back_graphics() {
        for io in [
            Driver {
                fail_ram: true,
                ..Default::default()
            },
            Driver {
                ignore_ram: true,
                ..Default::default()
            },
            Driver::default(),
        ] {
            assert!(adjust(&io, 200, true, || io.fail_ram
                || io.ignore_ram
                || io.core.get() == 0)
            .is_err());
            assert!(sample(&io, 200).unwrap().matches(false));
            assert_eq!(io.writes.borrow().last(), Some(&(0, 0)));
        }
    }

    #[test]
    fn reset_preserves_unknown_memory_and_still_clears_graphics() {
        let io = Driver {
            core: Cell::new(100),
            ram: Cell::new(250),
            ..Default::default()
        };
        assert!(adjust(&io, 200, false, || false).is_err());
        assert_eq!(io.ram.get(), 250);
        assert_eq!(io.core.get(), 0);
    }
}
