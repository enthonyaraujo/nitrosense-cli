use crate::control::{Acer, AppResult};
use crate::service::{self, Session};
use serde_json::{json, Value};
use std::time::Duration;

pub const KEYS: [&str; 3] = ["battery-limit", "backlight-timeout", "usb-charging"];

fn read_timeout(sdk: &mut impl Acer) -> AppResult<bool> {
    let v = sdk.get("backlight")?;
    if v == 1 || v == "1" || v == true {
        return Ok(true);
    }
    if v == 0 || v == "0" || v == false {
        return Ok(false);
    }
    Err("Unknown keyboard timeout state.".into())
}

pub(crate) fn keyboard(sdk: &mut impl Acer, op: &str, wait: impl Fn(Duration)) -> AppResult<Value> {
    if !matches!(op, "on" | "off" | "status") {
        return Err("Invalid backlight action.".into());
    }
    let mut enabled = read_timeout(sdk)?;
    let wanted = op == "on";
    let changed = op != "status" && enabled != wanted;
    if changed {
        sdk.call("set-backlight", json!(u8::from(wanted)))?;
        for ms in [500, 2500] {
            wait(Duration::from_millis(ms));
            enabled = read_timeout(sdk)?;
            if enabled != wanted {
                return Err("Keyboard timeout change not confirmed by Acer.".into());
            }
        }
    }
    Ok(
        json!({"setting":"backlight-timeout","enabled":enabled,"changed":changed,
              "timeoutSeconds": enabled.then_some(30)}),
    )
}

pub fn execute(key: &str, op: &str) -> AppResult<Value> {
    if !KEYS.contains(&key) || !matches!(op, "status" | "on" | "off") {
        return Err("Invalid device option or action.".into());
    }
    if key == "backlight-timeout" {
        keyboard(&mut Session::open()?, op, std::thread::sleep)
    } else {
        service::device_wmi(key, op)
    }
}

pub fn settings() -> Value {
    let mut rows = json!({});
    let batch = service::wmi_settings();
    for key in ["battery-limit", "usb-charging"] {
        rows[key] = match &batch {
            Ok(data)
                if data[key]["setting"] == key
                    && (data[key]["enabled"].is_boolean() || data[key]["error"].is_string()) =>
            {
                data[key].clone()
            }
            Ok(_) => json!({"setting":key, "error":"Invalid firmware state."}),
            Err(error) => json!({"setting":key, "error":error}),
        };
    }
    let key = "backlight-timeout";
    rows[key] =
        execute(key, "status").unwrap_or_else(|error| json!({"setting":key, "error":error}));
    rows
}

pub fn describe(v: &Value) -> String {
    let key = crate::label(v, "setting");
    if let Some(error) = v["error"].as_str() {
        return format!("{key}: unavailable ({error})");
    }
    let enabled = v["enabled"] == true;
    let state = if enabled { "on" } else { "off" };
    let detail = match key {
        "battery-limit" => format!("{}%", v["limitPercent"]),
        "backlight-timeout" => (if enabled { "30 s" } else { "no 30 s timeout" }).to_owned(),
        _ => v["cutoffPercent"]
            .as_u64()
            .map_or_else(|| "unknown cutoff".into(), |n| format!("cutoff {n}%")),
    };
    let confirmation = if v["changed"] == true {
        " | Verified after 3 s."
    } else {
        ""
    };
    format!("{key}: {state} ({detail}){confirmation}")
}
