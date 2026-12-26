use crate::control::{self, Acer, AppResult, Setting};
use crate::fan;
use crate::service::{self, Session};
use serde_json::{json, Value};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

pub(crate) fn directory() -> AppResult<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is missing.")?;
    Ok(PathBuf::from(local)
        .join("NitroSense-CLI")
        .join("preferences"))
}

fn read(dir: &Path, name: &str) -> AppResult<Option<String>> {
    match fs::read_to_string(dir.join(name)) {
        Ok(s) => Ok(Some(s.trim().to_owned())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn write(dir: &Path, name: &str, value: &str) -> AppResult<()> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = file
        .write_all(value.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&temp, dir.join(name))) {
        let _ = fs::remove_file(&temp);
        return Err(e.to_string());
    }
    Ok(())
}

pub fn portuguese() -> bool {
    directory()
        .and_then(|dir| read(&dir, "language.txt"))
        .ok()
        .flatten()
        .as_deref()
        == Some("pt-BR")
}

pub fn save_language(pt: bool) -> AppResult<()> {
    write(
        &directory()?,
        "language.txt",
        if pt { "pt-BR" } else { "en" },
    )
}

fn source(hw: &mut impl Acer) -> AppResult<&'static str> {
    match control::power(&hw.get("power")?)? {
        "ac" => Ok("ac"),
        "battery" => Ok("battery"),
        _ => Err("Unknown power source. No preference selected.".into()),
    }
}

fn check(hw: &mut impl Acer, expected: &str) -> AppResult<()> {
    if source(hw)? != expected {
        return Err("Power source changed. Check status and retry.".into());
    }
    Ok(())
}

fn validate(supply: &str, setting: Setting, value: &str) -> AppResult<()> {
    if setting == Setting::Fan && value.starts_with("custom ") {
        return fan::parse_saved(value).map(|_| ());
    }
    let code = setting.code(value)?;
    if setting == Setting::Mode && !control::available(supply, code) {
        return Err(format!("Cannot use {value} on {supply}."));
    }
    Ok(())
}

fn profile(dir: &Path, supply: &str) -> AppResult<Value> {
    let mut saved = json!({});
    for kind in [Setting::Mode, Setting::Fan] {
        let key = kind.key();
        if let Some(value) = read(dir, &format!("{supply}-{key}.txt"))? {
            validate(supply, kind, &value)?;
            saved[key] = Value::String(value);
        }
    }
    Ok(saved)
}

pub fn remember(hw: &mut impl Acer, kind: Setting, target: &str) -> AppResult<Value> {
    if kind == Setting::Fan {
        crate::power::ensure()?;
    }
    remember_at(&directory()?, hw, kind, target, thread::sleep)
}

pub fn custom(hw: &mut impl Acer, rpm: [u64; 2]) -> AppResult<Value> {
    let dir = directory()?;
    let supply = source(hw)?;
    crate::power::ensure()?;
    let mut result = fan::tune(hw, rpm, supply, thread::sleep)?;
    check(hw, supply)?;
    write(
        &dir,
        &format!("{supply}-fan.txt"),
        crate::label(&result, "preference"),
    )
    .map_err(|e| format!("Fan settings applied but not saved: {e}"))?;
    result["savedFor"] = json!(supply);
    Ok(result)
}

pub(crate) fn remember_at(
    dir: &Path,
    hw: &mut impl Acer,
    kind: Setting,
    target: &str,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    let supply = source(hw)?;
    validate(supply, kind, target)?;
    let mut result = control::change(hw, kind, target, wait)?;
    check(hw, supply)?;
    write(dir, &format!("{supply}-{}.txt", kind.key()), target)
        .map_err(|e| format!("Firmware confirmed the setting, but saving failed: {e}"))?;
    result["savedFor"] = json!(supply);
    Ok(result)
}

fn snapshot(dir: &Path, hw: &mut impl Acer) -> AppResult<Value> {
    let state = control::status(hw)?;
    let supply = crate::label(&state, "power");
    let mode = crate::label(&state, "mode");
    let fan = state["fanPreference"]
        .as_str()
        .unwrap_or_else(|| crate::label(&state, "fan"));
    validate(supply, Setting::Mode, mode)?;
    validate(supply, Setting::Fan, fan)
        .map_err(|_| "Unsupported fan configuration. Choose auto, max or a custom target.")?;
    check(hw, supply)?;
    write(dir, &format!("{supply}-mode.txt"), mode)?;
    write(dir, &format!("{supply}-fan.txt"), fan)?;
    Ok(json!({"source":supply,"mode":mode,"fan":fan,
        "message":format!("Saved {supply}: {mode}, fan {fan}.")}))
}

pub(crate) fn apply(
    dir: &Path,
    hw: &mut impl Acer,
    supply: &str,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    let mut saved = profile(dir, supply)?;
    let mut confirmed = vec![];
    for kind in [Setting::Mode, Setting::Fan] {
        if let Some(value) = saved[kind.key()].as_str() {
            check(hw, supply)?;
            if kind == Setting::Fan && value.starts_with("custom ") {
                fan::restore(hw, value, &wait)?;
            } else {
                control::change(hw, kind, value, &wait)?;
            }
            confirmed.push(format!("{} {value}", kind.key()));
        }
    }
    let msg = if confirmed.is_empty() {
        format!("No preferences for {supply}. Nothing to restore.")
    } else {
        format!("Verified {supply}: {}.", confirmed.join(", "))
    };
    saved["source"] = json!(supply);
    saved["message"] = json!(msg);
    Ok(saved)
}

fn restore(dir: &Path) -> AppResult<Value> {
    if ![
        "ac-mode.txt",
        "ac-fan.txt",
        "battery-mode.txt",
        "battery-fan.txt",
    ]
    .iter()
    .any(|name| dir.join(name).exists())
    {
        return Ok(json!({"message":"No preferences saved. Nothing to restore."}));
    }
    // Retry startup only. Never resend a write after a timeout or a reversion.
    let mut failure = String::new();
    for seconds in [0, 2, 5, 10] {
        thread::sleep(Duration::from_secs(seconds));
        let mut hw = match Session::open() {
            Ok(hw) => hw,
            Err(e) => {
                failure = e;
                continue;
            }
        };
        match source(&mut hw) {
            Ok(supply) => {
                crate::power::ensure()?;
                return apply(dir, &mut hw, supply, thread::sleep);
            }
            Err(err) => failure = err,
        }
    }
    Err(failure)
}

fn describe(profile: &Value) -> String {
    let field = |key: &str| profile[key].as_str().unwrap_or("--");
    format!("mode {} | fan {}", field("mode"), field("fan"))
}

pub fn run(operation: &str) -> AppResult<Value> {
    if matches!(operation, "apply" | "enable" | "save") {
        crate::hardware::model::require_profile()?;
    }
    let dir = directory()?;
    if operation == "save" {
        return snapshot(&dir, &mut Session::open()?);
    }
    if operation == "apply" {
        let result = restore(&dir);
        match &result {
            Ok(v) => write(&dir, "last-restore.txt", crate::label(v, "message"))?,
            Err(e) => {
                let _ = write(&dir, "last-restore.txt", &format!("Failed: {e}"));
            }
        }
        return result;
    }
    let mut data = service::login(operation)?;
    let ac = profile(&dir, "ac")?;
    let battery = profile(&dir, "battery")?;
    let last = read(&dir, "last-restore.txt")?;
    let enabled = if data["enabled"] == true {
        "enabled"
    } else {
        "disabled"
    };
    let mut message = format!(
        "Login restore: {enabled}\nAC       {}\nBattery  {}",
        describe(&ac),
        describe(&battery)
    );
    if let Some(s) = &last {
        message.push_str(&format!("\nLast restore: {s}"));
    }
    if ac == json!({}) && battery == json!({}) {
        message.push_str("\nNo preferences yet. Run nitrosense persist save or set a mode or fan.");
    }
    data["ac"] = ac;
    data["battery"] = battery;
    data["last"] = json!(last);
    data["message"] = json!(message);
    Ok(data)
}
pub fn last_event() -> AppResult<String> {
    Ok(read(&directory()?, "last-power.txt")?.unwrap_or_default())
}

pub fn log_event(message: &str) {
    if let Ok(dir) = directory() {
        let _ = write(&dir, "last-power.txt", message);
    }
}

pub fn transition() -> AppResult<String> {
    let mut hw = Session::open()?;
    let power = source(&mut hw);
    if power.as_deref() != Ok("ac") && crate::power::owns_offset() {
        hw.leave_performance()?;
    }
    let supply = power?;
    let dir = directory()?;
    let current = hw.mode()?;
    if !control::available(supply, current) {
        control::change(&mut hw, Setting::Mode, "balanced", thread::sleep)?;
    }
    let report = apply(&dir, &mut hw, supply, thread::sleep)?;
    Ok(crate::label(&report, "message").to_owned())
}
