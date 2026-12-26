mod settings;
mod wmi;

use crate::control::{self, Acer, AppResult};

use serde_json::{json, Value};
use std::{ptr::null_mut};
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

pub struct Session {
    wmi: Wmi,
}
impl Session {
    pub fn open() -> AppResult<Self> {
        if bios("SystemProductName")? != "Nitro ANV15-51" || bios("BIOSVersion")? != "V1.60" {
            return Err("This build requires a Nitro ANV15-51 with BIOS V1.60.".into());
        }
        Ok(Self {
            wmi: Wmi::open()?,
        })
    }
    fn gaming(&self, method: &str, arg: Input) -> AppResult<u64> {
        let result = self
            .wmi
            .invoke("AcerGamingFunction", method, &[("gmInput", arg)])?
            .number("gmOutput")?;
        if result & 255 != 0 {
            return Err(format!("{method} firmware error {}.", result & 255));
        }
        Ok(result >> 8)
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
        let channel = |name: &str, id| -> AppResult<Value> {
            let percent = self.gaming("GetGamingFanSpeed", Input::Word(id))?;
            if percent > 100 {
                return Err("Invalid fan percentage.".into());
            }
            Ok(
                json!({"fan_name":name,"fan_index":0,"fan_custom_auto":u8::from(mode!=2),"fan_custom_speed":percent}),
            )
        };
        Ok(json!({"mode":mode,"custom_fan_data":[channel("CPU",1)?,channel("GPU",4)?]}))
    }
    fn behavior(&self, mode: u64) -> AppResult<()> {
        self.set("SetGamingFanBehavior", behavior_word(mode)?)
    }
    fn write_fan(&self, value: &Value) -> AppResult<()> {
        let mode = value["mode"].as_u64().ok_or("Missing fan mode.")?;
        if mode != 2 {
            return self.behavior(mode);
        }
        let [cpu, gpu] = crate::fan::manual(value).ok_or("Missing CPU/GPU percentages.")?;
        if !(30..=100).contains(&cpu) || !(30..=100).contains(&gpu) {
            return Err("Invalid manual fan speed.".into());
        }
        for id in [0x201, 0x601] {
            if !(1..=20000).contains(&self.sensor(id)?) {
                return Err("Both fans must report positive RPM.".into());
            }
        }
        let write = || -> AppResult<()> {
            self.behavior(2)?;
            self.set("SetGamingFanSpeed", 1 | (cpu << 8))?;
            self.set("SetGamingFanSpeed", 4 | (gpu << 8))?;
            if crate::fan::manual(&self.fan()?) != Some([cpu, gpu]) {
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
    pub fn temperatures(&self) -> Value {
        let read = |id| self.sensor(id).ok().filter(|t| (1..=120).contains(t));
        json!({"cpu":read(0x101),"gpu":read(0xa01)})
    }
}

impl Acer for Session {
    fn call(&mut self, op: &str, value: Value) -> AppResult<Value> {
        Ok(match op{
            "temperatures"=>self.temperatures(),
            "version"=>json!("WMI/ACPI"),
            "power"=>json!(u8::from(supply()?=="ac")),
            "mode"=>json!(self.mode()?),
            "modes"=>{
                let mask=self.misc(10)?;
                json!(control::MODES.iter().filter_map(|&(n,_)|(mask&(1<<n)!=0).then_some(n)).collect::<Vec<_>>())
            }
            "fan"=>self.fan()?,
            "fans"=>json!(["CPU","GPU"].map(|name|json!({"fan_name":name,"fan_index":0,"fan_custom_min_speed":30,"fan_custom_max_speed":100}))),
            "set-fan"=>{self.write_fan(&value)?;json!(true)}
            "rpm"=>json!({"cpu":self.sensor(0x201).ok(),"gpu":self.sensor(0x601).ok()}),
            "backlight"=>json!(self.timeout()?),
            "set-backlight"=>{self.write_timeout(match value.as_u64(){Some(1)=>true,Some(0)=>false,_=>return Err("Invalid keyboard switch.".into())})?;json!(true)}
            _=>return Err(format!("Unknown hardware operation {op}.")),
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
