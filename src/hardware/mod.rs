mod gpu;
pub mod model;
mod settings;
mod smbios;
pub mod v15;
mod wmi;

use crate::control::{self, Acer, AppResult};
use gpu::Gpu;
use serde_json::{json, Value};
use std::{ptr::null_mut, thread, time::Duration};
use winapi::um::{
    winbase::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
    winreg::*,
};
use wmi::{Input, Wmi};

fn bios(name: &str) -> AppResult<String> {
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut buf = [0u16; 128];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(r"HARDWARE\DESCRIPTION\System\BIOS").as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr() as _,
            &mut size,
        )
    };
    if result != 0 {
        return Err(format!("Cannot check {name}."));
    }
    Ok(String::from_utf16_lossy(&buf)
        .trim_end_matches('\0')
        .to_owned())
}

pub fn supply() -> AppResult<&'static str> {
    let mut p: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut p) } != 0 {
        match p.ACLineStatus {
            0 => return Ok("battery"),
            1 => return Ok("ac"),
            _ => {}
        }
    }
    Err("Unknown power source.".into())
}

fn decode_behavior(word: u64) -> AppResult<u64> {
    match (word & 3, (word >> 6) & 3) {
        (1, 1) => Ok(0),
        (2, 2) => Ok(1),
        (3, 3) => Ok(2),
        _ => Err("Mixed or unknown CPU/GPU fan behavior.".into()),
    }
}
fn behavior_word(mode: u64) -> AppResult<u64> {
    if mode > 2 {
        return Err("Unsupported fan behavior.".into());
    }
    let code = mode + 1;
    Ok(9 | (code << 16) | (code << 22))
}

fn fan_limits() -> Value {
    json!(
        ["CPU", "GPU"].map(|name| json!({"fan_name":name,"fan_index":0,
        "fan_custom_min_speed":crate::fan::FLOOR,"fan_custom_max_speed":100}))
    )
}

fn fan_data(mode: u64, percent: [u64; 2]) -> AppResult<Value> {
    if percent.iter().any(|&p| p > 100) {
        return Err("Invalid fan percentage.".into());
    }
    let rows = [0, 1].map(|i| {
        json!({"fan_name":(["CPU","GPU"][i]),"fan_index":0,
        "fan_custom_auto":u8::from(mode!=2),"fan_custom_speed":percent[i]})
    });
    Ok(json!({"mode":mode,"custom_fan_data":rows}))
}

fn manual_words(percent: [u64; 2]) -> AppResult<[u64; 2]> {
    if !percent
        .iter()
        .all(|p| (crate::fan::FLOOR..=100).contains(p))
    {
        return Err("Invalid manual fan speed.".into());
    }
    Ok([1 | (percent[0] << 8), 4 | (percent[1] << 8)])
}

pub struct Session {
    model: &'static str,
    wmi: Wmi,
    _lock: crate::power::Lock,
}

impl Wmi {
    fn gaming(&self, method: &str, arg: Input) -> AppResult<u64> {
        let result = self
            .invoke("AcerGamingFunction", method, &[("gmInput", arg)])?
            .number("gmOutput")?;
        if result & 255 != 0 {
            return Err(format!("{method} firmware error {}.", result & 255));
        }
        Ok(result >> 8)
    }
}

impl Session {
    pub fn open() -> AppResult<Self> {
        let profile = model::require_profile()?;
        Self::connect(profile.model, profile.instance)
    }
    fn connect(model: &'static str, instance: &str) -> AppResult<Self> {
        let lock = crate::power::Lock::hardware()?;
        Ok(Self {
            model,
            wmi: Wmi::open(instance)?,
            _lock: lock,
        })
    }
    pub fn reset_managed() -> AppResult<()> {
        Self::reset_locked(crate::power::Lock::hardware()?).map(drop)
    }
    pub(crate) fn reset_locked(lock: crate::power::Lock) -> AppResult<crate::power::Lock> {
        if !crate::power::owns_offset() {
            return Ok(lock);
        }
        // Reset clocks before connecting to WMI. CIM and firmware telemetry
        // can be temporarily unavailable on resume and during AC loss.
        let name = model::basic_model()
            .or_else(|| model::require_profile().ok().map(|p| p.model))
            .ok_or("Cannot identify the GPU platform during recovery.")?;
        let reset = Gpu::open(name).and_then(|gpu| gpu.performance(false));
        let session = Self {
            model: name,
            wmi: Wmi::open(v15::INSTANCE)?,
            _lock: lock,
        };
        session.finish_reset(reset)?;
        Ok(session._lock)
    }
    fn gaming(&self, method: &str, arg: Input) -> AppResult<u64> {
        self.wmi.gaming(method, arg)
    }
    fn set(&self, method: &str, value: u64) -> AppResult<()> {
        if self.gaming(method, Input::Long(value))? != 0 {
            return Err(format!("Unexpected {method} response."));
        }
        Ok(())
    }
    fn misc(&self, code: u32) -> AppResult<u64> {
        self.gaming("GetGamingMiscSetting", Input::Word(code))
    }
    pub fn mode(&self) -> AppResult<u64> {
        let value = self.misc(11)?;
        if !control::MODES.iter().any(|&(id, _)| id == value) {
            return Err(format!("Unknown firmware profile {value}."));
        }
        Ok(value)
    }
    fn sensor(&self, code: u32) -> AppResult<u64> {
        Ok(self.gaming("GetGamingSysInfo", Input::Word(code))? & 65535)
    }
    fn fan(&self) -> AppResult<Value> {
        let mode = decode_behavior(self.gaming("GetGamingFanBehavior", Input::Word(9))?)?;
        let channel = |id| self.gaming("GetGamingFanSpeed", Input::Word(id));
        fan_data(mode, [channel(1)?, channel(4)?])
    }
    fn behavior(&self, mode: u64) -> AppResult<()> {
        self.set("SetGamingFanBehavior", behavior_word(mode)?)
    }
    fn write_fan(&self, value: &Value) -> AppResult<()> {
        let mode = value["mode"].as_u64().ok_or("Missing fan mode.")?;
        if mode != 2 {
            return self.behavior(mode);
        }
        let percent = crate::fan::manual(value).ok_or("Missing CPU/GPU percentages.")?;
        let words = manual_words(percent)?;
        for id in [0x201, 0x601] {
            if !(1..=20000).contains(&self.sensor(id)?) {
                return Err("Both fans must report positive RPM.".into());
            }
        }
        let write = || -> AppResult<()> {
            self.behavior(2)?;
            for word in words {
                self.set("SetGamingFanSpeed", word)?;
            }
            if crate::fan::manual(&self.fan()?) != Some(percent) {
                return Err("Manual speed readback failed.".into());
            }
            Ok(())
        };
        if let Err(e) = write() {
            self.behavior(0)
                .map_err(|reset| format!("{e} Automatic fan recovery failed: {reset}"))?;
            return Err(format!("{e} Requested automatic fans."));
        }
        Ok(())
    }
    fn set_mode(&self, mode: u64) -> AppResult<()> {
        self.set("SetGamingMiscSetting", 11 | (mode << 8))
    }
    fn write_mode(&self, target: u64) -> AppResult<()> {
        let source = supply()?;
        if !control::available(source, target) || self.misc(10)? & (1 << target) == 0 {
            return Err(format!("Mode unavailable on {source}."));
        }
        let before = self.mode()?;
        let owned = crate::power::owns_offset();
        let gpu = if before == 4 || target == 4 || owned {
            Some(Gpu::open(self.model)?)
        } else {
            None
        };
        if let Some(gpu) = &gpu {
            if target == 4 {
                gpu.preflight()?;
                if !owned && !gpu.sample()?.matches(false) {
                    return Err("Existing GPU offsets are not owned by this monitor.".into());
                }
            } else if owned {
                gpu.performance(false)?;
            } else if !gpu.sample()?.matches(false) {
                return Err("Exit the external overclock before switching modes.".into());
            }
        }
        if target != 4 && owned {
            crate::power::mark_offset(false)?;
        }
        if supply()? != source || self.mode()? != before {
            return Err("Power or mode changed before write.".into());
        }
        let apply = || -> AppResult<()> {
            if before != target {
                self.set_mode(target)?;
            }
            thread::sleep(Duration::from_millis(250));
            if supply()? != source || self.mode()? != target {
                return Err("Mode or power source changed.".into());
            }
            if target == 4 {
                if !crate::power::supports_v15() {
                    return Err("Power monitor stopped.".into());
                }
                crate::power::mark_offset(true)?;
                let device = gpu.as_ref().ok_or("Missing NVIDIA device.")?;
                device.performance(true)?;
                if supply()? != "ac" || !crate::power::supports_v15() {
                    device.performance(false)?;
                    return Err("Power or monitor changed during GPU adjustment.".into());
                }
            }
            Ok(())
        };
        if let Err(e) = apply() {
            if target == 4 {
                let reset = self.leave_performance();
                return Err(match reset {
                    Ok(()) => format!("{e} Performance canceled."),
                    Err(other) => format!("{e} Recovery: {other}"),
                });
            }
            return Err(e);
        }
        Ok(())
    }
    pub fn leave_performance(&self) -> AppResult<()> {
        let reset = if crate::power::owns_offset() {
            Gpu::open(self.model).and_then(|gpu| gpu.performance(false))
        } else {
            Ok(())
        };
        self.finish_reset(reset)
    }
    fn finish_reset(&self, reset: AppResult<()>) -> AppResult<()> {
        if self.mode()? == 4 {
            self.set_mode(1)?;
            thread::sleep(Duration::from_millis(500));
            if self.mode()? != 1 {
                return Err("Balanced mode was not confirmed during GPU recovery.".into());
            }
        }
        reset?;
        crate::power::mark_offset(false)
    }
    pub fn temperatures(&self) -> Value {
        let read = |id| self.sensor(id).ok().filter(|t| (1..=120).contains(t));
        json!({"cpu":read(0x101),"gpu":read(0xa01)})
    }
}

impl Acer for Session {
    fn cancel_performance(&mut self) -> AppResult<()> {
        if crate::power::owns_offset() {
            self.leave_performance()?;
        }
        Ok(())
    }
    fn prepare_mode(&mut self, code: u64) -> AppResult<()> {
        if !control::available(supply()?, code) {
            return Err("Mode unavailable on this power source.".into());
        }
        if code == 4 {
            let gpu = Gpu::open(self.model)?;
            gpu.preflight()?;
            crate::power::ensure()?;
            if !crate::power::supports_v15() {
                return Err("Stop the older power monitor before applying Performance.".into());
            }
            if !crate::power::owns_offset() && !gpu.sample()?.matches(false) {
                return Err("Existing GPU offsets are not owned by this monitor.".into());
            }
        } else if model::basic_model().is_none() {
            crate::power::ensure()?;
        }
        if code != 4 && crate::power::owns_offset() && self.mode()? == code {
            self.leave_performance()?;
        }
        Ok(())
    }
    fn gpu_offset(&mut self) -> AppResult<Option<control::Clocks>> {
        Gpu::open(self.model)?.sample().map(Some)
    }
    fn call(&mut self, op: &str, value: Value) -> AppResult<Value> {
        Ok(match op {
            "temperatures" => self.temperatures(),
            "version" => json!("WMI/ACPI"),
            "power" => json!(u8::from(supply()? == "ac")),
            "mode" => json!(self.mode()?),
            "modes" => {
                let mask = self.misc(10)?;
                json!(control::MODES
                    .iter()
                    .filter_map(|&(n, _)| (mask & (1 << n) != 0).then_some(n))
                    .collect::<Vec<_>>())
            }
            "set-mode" => {
                self.write_mode(value.as_u64().ok_or("Missing mode.")?)?;
                json!(true)
            }
            "fan" => self.fan()?,
            "fans" => fan_limits(),
            "set-fan" => {
                self.write_fan(&value)?;
                json!(true)
            }
            "rpm" => json!({"cpu":self.sensor(0x201).ok(),"gpu":self.sensor(0x601).ok()}),
            "backlight" => json!(self.timeout()?),
            "set-backlight" => {
                self.write_timeout(match value.as_u64() {
                    Some(1) => true,
                    Some(0) => false,
                    _ => return Err("Invalid keyboard switch.".into()),
                })?;
                json!(true)
            }
            _ => return Err(format!("Unknown hardware operation {op}.")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fan_bits_are_direction_specific() {
        for (mode, input, output) in [
            (0, 0x410009, 0x41),
            (1, 0x820009, 0x82),
            (2, 0xc30009, 0xc3),
        ] {
            assert_eq!(behavior_word(mode).unwrap(), input);
            assert_eq!(decode_behavior(output).unwrap(), mode);
        }
        assert!(decode_behavior(0x81).is_err());
        assert!(behavior_word(3).is_err());
    }
}
