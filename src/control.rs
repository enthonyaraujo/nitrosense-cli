use serde_json::{json, Value};
use std::time::Duration;

pub type AppResult<T> = Result<T, String>;
pub const MODES: &[(u64, &str)] = &[
    (0, "quiet"),
    (1, "balanced"),
    (4, "performance"),
    (6, "eco"),
];
pub const FANS: &[(u64, &str)] = &[(0, "auto"), (1, "max")];
const CONFIG: &str = r"C:\ProgramData\OEM\NitroSense\ProfilePool\config.json";

pub trait Acer {
    fn call(&mut self, op: &str, value: Value) -> AppResult<Value>;
    fn get(&mut self, op: &str) -> AppResult<Value> {
        self.call(op, Value::Null)
    }
}

fn num(value: &Value) -> AppResult<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .ok_or_else(|| "Invalid numeric response from Acer.".into())
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Setting {
    Mode,
    Fan,
}

impl Setting {
    pub fn key(self) -> &'static str {
        match self {
            Self::Mode => "mode",
            Self::Fan => "fan",
        }
    }

    pub fn options(self) -> &'static [(u64, &'static str)] {
        match self {
            Self::Mode => MODES,
            Self::Fan => FANS,
        }
    }

    fn name(self, code: u64) -> &'static str {
        if self == Self::Fan && code == 2 {
            return "custom";
        }
        self.options()
            .iter()
            .find(|(id, _)| *id == code)
            .map_or("unknown", |(_, v)| *v)
    }

    pub fn code(self, name: &str) -> AppResult<u64> {
        self.options()
            .iter()
            .find(|(_, v)| *v == name)
            .map(|(v, _)| *v)
            .ok_or_else(|| format!("Invalid {}. Use 'nitrosense --help'.", self.key()))
    }

    fn read(self, value: &Value) -> AppResult<u64> {
        match self {
            Self::Mode => num(value),
            Self::Fan => num(&value["mode"]),
        }
    }
}

pub(crate) fn power(value: &Value) -> AppResult<&'static str> {
    Ok(match num(value)? {
        1..=3 => "ac",
        0 | 4 | 8 | 12 => "battery",
        _ => "unknown",
    })
}

pub(crate) fn available(supply: &str, code: u64) -> bool {
    matches!((supply, code), ("ac", 0 | 1 | 4) | ("battery", 1 | 6))
}

pub fn decode_wmi(raw: u64) -> AppResult<Value> {
    let name = Setting::Mode.name(raw >> 8);
    if raw & 255 != 0 || name == "unknown" {
        return Err(format!("Unknown WMI value 0x{raw:04X}."));
    }
    Ok(json!({"mode":name, "code":format!("0x{raw:04X}")}))
}

/// Preserve the scenario view in a local snapshot. Never modify the OEM file.
pub fn profiles() -> AppResult<Value> {
    let dir = crate::persist::directory()?;
    let local = dir.join("profiles.json");
    match std::fs::read_to_string(&local) {
        Ok(text) => {
            let rows: Value =
                serde_json::from_str(&text).map_err(|_| "Invalid local profiles.json.")?;
            if !rows.is_array() {
                return Err("Invalid local profiles.json.".into());
            }
            Ok(rows)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = match std::fs::read_to_string(CONFIG) {
                Ok(text) => text,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!([])),
                Err(e) => return Err(e.to_string()),
            };
            let rows = parse_profiles(&text)?;
            if !rows.as_array().unwrap().is_empty() {
                crate::persist::write(&dir, "profiles.json", &rows.to_string())?;
            }
            Ok(rows)
        }
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn parse_profiles(text: &str) -> AppResult<Value> {
    let config: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "Invalid scenario file.")?;
    let scenario = &config["Scenario"];
    let active = num(&scenario["active"])?;
    let items = scenario["profiles"]
        .as_array()
        .ok_or("No saved scenarios.")?;
    let mut rows = Vec::new();
    for (index, p) in items.iter().enumerate() {
        let name: String = p["name"]
            .as_str()
            .unwrap_or("?")
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        rows.push(json!({
            "name":name, "active":index as u64 == active,
            "ac": Setting::Mode.name(num(&p["opMode"])?),
            "battery": Setting::Mode.name(num(&p["dcMode"])?),
            "fan": Setting::Fan.name(num(&p["fanControl"]["mode"])?),
        }));
    }
    Ok(Value::Array(rows))
}

pub fn status(acer: &mut impl Acer) -> AppResult<Value> {
    let version = acer.get("version")?;
    let supply = power(&acer.get("power")?)?;
    let mode = Setting::Mode.name(num(&acer.get("mode")?)?);
    let current = acer.get("fan")?;
    let fan = Setting::Fan.name(num(&current["mode"])?);
    let mut state = json!({"service":version, "power":supply, "mode":mode, "fan":fan});
    if let Some(percent) = crate::fan::manual(&current) {
        state["fanPreference"] = json!(crate::fan::saved(percent));
    }
    Ok(state)
}

pub fn rpm(acer: &mut impl Acer) -> AppResult<Value> {
    let values = acer.get("rpm")?;
    let cpu = num(&values["cpu"]).ok();
    let gpu = num(&values["gpu"]).ok();
    if cpu.is_none() && gpu.is_none() {
        return Err("Fan speeds unavailable.".into());
    }
    Ok(json!({"cpu":cpu, "gpu":gpu}))
}

pub fn change(
    acer: &mut impl Acer,
    setting: Setting,
    target: &str,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    let code = setting.code(target)?;
    let current = acer.get(setting.key())?;
    let before = setting.read(&current)?;
    if before == code {
        return Ok(
            json!({"changed":false,"setting":setting.key(),"previous":target,"current":target}),
        );
    }
    match setting {
        Setting::Mode => {
            let modes = acer.get("modes")?;
            let supported = modes.as_array().ok_or("Missing mode capabilities.")?;
            if !supported.iter().any(|v| num(v) == Ok(code)) {
                return Err(format!("Mode '{target}' is not supported by this device."));
            }
            let supply = power(&acer.get("power")?)?;
            if !available(supply, code) {
                return Err(format!("Cannot use {target} with power source '{supply}'."));
            }
            acer.call("set-mode", json!(code))?;
        }
        Setting::Fan => {
            if !acer.get("fans")?.as_array().is_some_and(|v| !v.is_empty())
                || !current["custom_fan_data"].is_array()
            {
                return Err("Missing fan control data. No change made.".into());
            }
            acer.call(
                "set-fan",
                json!({"mode":code,"custom_fan_data":current["custom_fan_data"]}),
            )?;
        }
    }
    for ms in [500, 2500] {
        wait(Duration::from_millis(ms));
        let actual = setting.read(&acer.get(setting.key())?)?;
        if actual != code {
            return Err(format!(
                "Change not confirmed. Acer reported {}.",
                setting.name(actual)
            ));
        }
    }
    Ok(
        json!({"changed":true,"setting":setting.key(),"previous":setting.name(before),"current":target}),
    )
}
