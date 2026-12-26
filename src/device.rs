use crate::control::{Acer, AppResult};
use crate::hardware::{model, v15, Session};
use serde_json::{json, Value};
use std::time::Duration;

pub const KEYS: [&str; 3] = ["battery-limit", "backlight-timeout", "usb-charging"];

fn read_timeout(hw: &mut impl Acer) -> AppResult<bool> {
    let v = hw.get("backlight")?;
    if v == 1 || v == "1" || v == true {
        return Ok(true);
    }
    if v == 0 || v == "0" || v == false {
        return Ok(false);
    }
    Err("Unknown keyboard timeout state.".into())
}

pub(crate) fn keyboard(hw: &mut impl Acer, op: &str, wait: impl Fn(Duration)) -> AppResult<Value> {
    if !matches!(op, "on" | "off" | "status") {
        return Err("Invalid backlight action.".into());
    }
    let mut enabled = read_timeout(hw)?;
    let wanted = op == "on";
    let changed = op != "status" && enabled != wanted;
    if changed {
        hw.call("set-backlight", json!(u8::from(wanted)))?;
        for ms in [500, 2500] {
            wait(Duration::from_millis(ms));
            enabled = read_timeout(hw)?;
            if enabled != wanted {
                return Err("Keyboard timeout change not confirmed by Acer.".into());
            }
        }
    }
    Ok(
        json!({"setting":"backlight-timeout","enabled":enabled,"changed":changed,"writable":true,
              "timeoutSeconds": enabled.then_some(30)}),
    )
}

fn require_interface(report: &Value, key: &str) -> AppResult<()> {
    let (feature, class) = match key {
        "battery-limit" => ("battery", "BatteryControl"),
        "backlight-timeout" | "usb-charging" => ("apge", "APGeAction"),
        _ => return Err("Invalid device option.".into()),
    };
    if report["v15"]["metadataMatch"] != true || report["interfaceEvidence"][feature] != "match" {
        return Err(format!("V15: missing or incompatible {class}."));
    }
    if key == "backlight-timeout" && report["v15"]["keyboardLayoutMatch"] != true {
        return Err("V15: unrecognized keyboard layout.".into());
    }
    Ok(())
}

fn with_session(
    op: impl FnOnce(&mut Session, Option<&Value>) -> AppResult<Value>,
) -> AppResult<Value> {
    if model::basic_model().is_some() {
        v15::with_checked_session(|hw, report| op(hw, Some(report)))
    } else {
        op(&mut Session::open()?, None)
    }
}

fn run(hw: &mut Session, report: Option<&Value>, key: &str, op: &str) -> AppResult<Value> {
    if let Some(report) = report {
        require_interface(report, key)?;
    }
    if key == "backlight-timeout" {
        keyboard(hw, op, std::thread::sleep)
    } else {
        hw.device(key, op)
    }
}

pub fn execute(key: &str, op: &str) -> AppResult<Value> {
    if !KEYS.contains(&key) || !matches!(op, "status" | "on" | "off") {
        return Err("Invalid device option or action.".into());
    }
    with_session(|hw, report| run(hw, report, key, op))
}

fn collect(mut read: impl FnMut(&str) -> AppResult<Value>) -> Value {
    let mut rows = json!({});
    for key in KEYS {
        rows[key] = read(key).unwrap_or_else(|error| json!({"setting":key,"error":error}));
    }
    rows
}

pub(crate) fn read_all(hw: &mut Session, report: Option<&Value>) -> Value {
    collect(|key| run(hw, report, key, "status"))
}

pub fn settings() -> Value {
    with_session(|hw, report| Ok(read_all(hw, report)))
        .unwrap_or_else(|error| collect(|_| Err(error.clone())))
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
    let confirmation = if v["writable"] == false {
        " | Read only."
    } else if v["changed"] == true {
        " | Verified after 3 s."
    } else {
        ""
    };
    format!("{key}: {state} ({detail}){confirmation}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_checks_isolate_each_missing_requirement() {
        for (platform, battery, apge, keyboard, expected) in [
            (true, "match", "match", true, [true, true, true]),
            (true, "absent", "match", true, [false, true, true]),
            (true, "match", "ambiguous", true, [true, false, false]),
            (true, "match", "match", false, [true, false, true]),
            (false, "match", "match", true, [false, false, false]),
        ] {
            let report = json!({"v15":{"metadataMatch":platform,"keyboardLayoutMatch":keyboard},
                "interfaceEvidence":{"battery":battery,"apge":apge}});
            let rows = collect(|key| {
                require_interface(&report, key)?;
                Ok(json!({"setting":key,"enabled":false}))
            });
            for (key, available) in KEYS.into_iter().zip(expected) {
                assert_eq!(rows[key]["setting"], key);
                assert_eq!(rows[key]["enabled"].is_boolean(), available);
                assert_eq!(rows[key]["error"].is_string(), !available);
            }
        }
    }
}
