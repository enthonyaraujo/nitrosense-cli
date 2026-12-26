mod settings;
mod wmi;

use crate::control::{Acer, AppResult};

use serde_json::{json, Value};
use std::{ptr::null_mut};
use winapi::um::{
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
}
impl Acer for Session {
    fn call(&mut self, op: &str, value: Value) -> AppResult<Value> {
        Ok(match op{
            "backlight"=>json!(self.timeout()?),
            "set-backlight"=>{self.write_timeout(match value.as_u64(){Some(1)=>true,Some(0)=>false,_=>return Err("Invalid keyboard switch.".into())})?;json!(true)}
            _=>return Err(format!("Unknown hardware operation {op}.")),
        })
    }
}
