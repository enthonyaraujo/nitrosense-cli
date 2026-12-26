mod control;
mod device;
mod fan;
mod hardware;
mod persist;
mod power;
mod service;
#[cfg(test)]
mod tests;
mod tui;

use control::{AppResult, Setting};
use hardware::{model, v15};
use serde_json::{json, Value};
use service::Session;
use std::io::IsTerminal;
use std::process::ExitCode;

const HELP: &str = include_str!("help.txt");

#[derive(Debug, PartialEq)]
enum Action {
    V15Check,
    Detect,
    Models,
    DirectMode(String),
    Power(String),
    Custom([u64; 2]),
    Settings,
    Device(String, String),
    Help,
    Version,
    Tui,
    Status,
    Hardware,
    Rpm,
    Profiles,
    Startup(String),
    Persist(String),
    Change(Setting, String),
}

fn parse(args: &[&str], machine: bool) -> AppResult<Action> {
    match args {
        [] if machine => Ok(Action::Status),
        [] | ["tui"] if !machine => Ok(Action::Tui),
        ["tui"] => Err("The interactive dashboard does not support --json.".into()),
        ["help" | "-h" | "--help"] => Ok(Action::Help),
        ["--version" | "-V"] => Ok(Action::Version),
        ["status"] => Ok(Action::Status),
        ["detect"] => Ok(Action::Detect),
        ["v15-check"] => Ok(Action::V15Check),
        ["models"] => Ok(Action::Models),
        ["hardware"] => Ok(Action::Hardware),
        ["rpm"] => Ok(Action::Rpm),
        ["fan", "custom", rpm] => Ok(Action::Custom([fan::target(rpm)?; 2])),
        ["fan", "custom", cpu, gpu] => Ok(Action::Custom([fan::target(cpu)?, fan::target(gpu)?])),
        ["profiles"] => Ok(Action::Profiles),
        ["settings"] => Ok(Action::Settings),
        [key] if device::KEYS.contains(key) => Ok(Action::Device(key.to_string(), "status".into())),
        [key, op] if device::KEYS.contains(key) && matches!(*op, "status" | "on" | "off") => {
            Ok(Action::Device(key.to_string(), op.to_string()))
        }
        ["persist"] | ["persist", "status"] => Ok(Action::Persist("status".into())),
        ["persist", op] if matches!(*op, "enable" | "disable" | "apply" | "save") => {
            Ok(Action::Persist(op.to_string()))
        }
        ["power"] => Ok(Action::Power("status".into())),
        ["power", op] if matches!(*op, "start" | "status" | "stop") => {
            Ok(Action::Power(op.to_string()))
        }
        ["startup"] | ["startup", "status"] => Ok(Action::Startup("status".into())),
        ["startup", op] if matches!(*op, "disable" | "restore") => {
            Ok(Action::Startup(op.to_string()))
        }
        ["mode", target, "--wmi"] => {
            Setting::Mode.code(target)?;
            Ok(Action::DirectMode(target.to_string()))
        }
        [key @ ("mode" | "fan"), target] => {
            let setting = if *key == "mode" {
                Setting::Mode
            } else {
                Setting::Fan
            };
            setting.code(target)?;
            Ok(Action::Change(setting, target.to_string()))
        }
        _ => Err("Invalid command. Run 'nitrosense --help' for usage.".into()),
    }
}

fn label<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("unavailable")
}

fn speed(value: &Value, key: &str) -> String {
    value[key]
        .as_u64()
        .map_or("--".into(), |v| format!("{v} RPM"))
}

fn temperature(state: &Value, key: &str) -> String {
    state["temperaturesC"][key]
        .as_u64()
        .map_or("--".into(), |v| format!("{v} °C"))
}

fn clock_text(v: &Value) -> String {
    let Some(core) = v["gpuOffsetMHz"].as_i64() else {
        return String::new();
    };
    let mut text = format!("GPU P0: {core:+} MHz");
    if let Some(ram) = v["gpuMemoryOffsetMHz"].as_i64() {
        text.push_str(&format!("  |  VRAM P0: {ram:+} MHz"));
    }
    text
}

fn render(action: &Action, v: &Value) -> String {
    match action {
        Action::Detect => model::describe(v, persist::portuguese()),
        Action::V15Check => format!(
            "{}  |  BIOS {}  |  V15 firmware check (read only)\n{}\nCPU {}  |  GPU {}\nAcer target on AC: GPU +{} MHz, VRAM +{} MHz{}\n{}",
            label(v, "model"),
            label(v, "bios"),
            render(&Action::Status, v),
            speed(&v["rpm"], "cpu"),
            speed(&v["rpm"], "gpu"),
            v["performanceTarget"]["coreMHz"],v["performanceTarget"]["memoryMHz"],
            v["gpuError"].as_str().map(|e|format!("\nGPU check: {e}")).unwrap_or_default(),
            render(&Action::Settings, &v["deviceSettings"])
        ),
        Action::Models => model::list_text(v),
        Action::Help => HELP.trim_end().into(),
        Action::Version => format!("nitrosense {}", env!("CARGO_PKG_VERSION")),
        Action::Status => format!(
            "{}  |  {}\nMode    {}\nFans    {}\nCPU     {}  |  GPU  {}{}",
            label(v, "service"),
            label(v, "power").to_uppercase(),
            label(v, "mode"),
            v["fanPreference"]
                .as_str()
                .unwrap_or_else(|| label(v, "fan")),
            temperature(v, "cpu"),
            temperature(v, "gpu"),
            if v["gpuOffsetMHz"].is_number(){format!("\n{}",clock_text(v))}else{String::new()}
        ),
        Action::Hardware => format!("Firmware    {} ({})", label(v, "mode"), label(v, "code")),
        Action::Device(..) => device::describe(v),
        Action::Settings => device::KEYS
            .iter()
            .map(|key| device::describe(&v[*key]))
            .collect::<Vec<_>>()
            .join("\n"),
        Action::Power(_) | Action::Startup(_) | Action::Persist(_) => {
            label(v, "message").to_owned()
        }
        Action::Rpm => format!("CPU    {}\nGPU    {}", speed(v, "cpu"), speed(v, "gpu")),
        Action::Custom(_) => label(v, "message").to_owned(),
        Action::Profiles => {
            if v.as_array().is_some_and(Vec::is_empty) {
                return "No imported scenarios. See 'nitrosense persist status' for local preferences.".into();
            }
            let mut lines = vec![format!(
                "  {:<28} {:<14} {:<14} {}",
                "SAVED SCENARIO", "AC", "BATTERY", "FANS"
            )];
            for row in v.as_array().unwrap() {
                lines.push(format!(
                    "{} {:<28} {:<14} {:<14} {}",
                    if row["active"] == true { "*" } else { " " },
                    label(row, "name"),
                    label(row, "ac"),
                    label(row, "battery"),
                    label(row, "fan")
                ));
            }
            lines.push(
                "* Active in the saved file. Use 'nitrosense status' for live settings.".into(),
            );
            lines.join("\n")
        }
        Action::DirectMode(_) => {
            let gpu = v["gpuOffsetMHz"]
                .as_i64()
                .map(|_| format!(" | {}",clock_text(v)))
                .unwrap_or_default();
            format!(
                "WMI mode {}{gpu} | Preferences unchanged.",
                label(v, "current")
            )
        }
        Action::Change(..) => {
            let message = if v["changed"] == true {
                format!(
                    "{}: {} -> {}  |  Verified after 3 s.",
                    label(v, "setting"),
                    label(v, "previous"),
                    label(v, "current")
                )
            } else {
                format!(
                    "{} is already {}.",
                    label(v, "setting"),
                    label(v, "current")
                )
            };
            let gpu = v["gpuOffsetMHz"]
                .as_i64()
                .map(|_| format!(" {}.",clock_text(v)))
                .unwrap_or_default();
            if v["persistent"] == false {
                return format!("{message}{gpu} Current session only.");
            }
            format!("{message}{gpu} Saved for {}.", label(v, "savedFor"))
        }
        Action::Tui => String::new(),
    }
}

fn run(args: &[&str], machine: bool) -> AppResult<()> {
    let action = parse(args, machine)?;
    let result = match &action {
        Action::Detect => model::detect()?,
        Action::V15Check => {
            let mut probe = v15::diagnostics()?;
            probe["access"] = json!("read-only");
            probe
        }
        Action::Models => model::models(),
        Action::Help => json!({"help":HELP.trim_end()}),
        Action::Version => json!({"version":env!("CARGO_PKG_VERSION")}),
        Action::Tui => {
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                return Err("A terminal is required. Use 'nitrosense --help' for commands.".into());
            }
            let (name, basic) = match (model::require_profile(), model::basic_model()) {
                (Ok(p), _) => (p.model, false),
                (_, Some(name)) => (name, true),
                _ => return tui::inventory().map_err(|e| e.to_string()),
            };
            if service::request_admin(false)? {
                return Ok(());
            }
            if basic && model::detect()?["access"] != "v15-basic" {
                return tui::inventory().map_err(|e| e.to_string());
            }
            return tui::run(name, basic).map_err(|e| e.to_string());
        }
        Action::Hardware => service::hardware()?,
        Action::Settings => device::settings(),
        Action::Device(key, op) => device::execute(key, op)?,
        Action::Startup(operation) => {
            if operation == "disable" {
                model::require_profile()?;
            }
            service::startup(operation)?
        }
        Action::Persist(operation) => persist::run(operation)?,
        Action::Power(operation) => power::command(operation)?,
        Action::Profiles => control::profiles()?,
        Action::Status if model::basic_model().is_some() => v15::check()?,
        Action::Rpm if model::basic_model().is_some() => v15::check()?["rpm"].take(),
        Action::Custom(rpm) if model::basic_model().is_some() => v15::custom(*rpm)?,
        Action::Change(kind, target) if model::basic_model().is_some() => {
            v15::change(*kind, target)?
        }
        Action::Status => control::status(&mut Session::open()?)?,
        Action::Rpm => control::rpm(&mut Session::open()?)?,
        Action::Custom(rpm) => persist::custom(&mut Session::open()?, *rpm)?,
        Action::DirectMode(target) => service::direct_mode(target)?,
        Action::Change(setting, target) => {
            persist::remember(&mut Session::open()?, *setting, target)?
        }
    };
    if matches!(&action, Action::Startup(_)) && result["status"] == "unverified" {
        return Err(label(&result, "message").to_owned());
    }
    if machine {
        println!("{result}");
    } else {
        println!("{}", render(&action, &result));
        if matches!(action, Action::Change(Setting::Mode, _)) {
            println!("Check with 'nitrosense hardware'.");
        }
    }
    if matches!(action, Action::Settings)
        && device::KEYS.iter().any(|k| result[*k]["error"].is_string())
    {
        return Err("Some device settings were unavailable.".into());
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut argv: Vec<_> = std::env::args().skip(1).collect();
    if argv == ["--power-worker"] {
        return if (model::require_profile().is_ok() || model::basic_model().is_some())
            && power::worker().is_ok()
        {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if argv == ["--login"] {
        if model::require_profile().is_err() {
            return ExitCode::SUCCESS;
        }
        return match service::request_admin(true) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) if persist::run("apply").is_ok() => ExitCode::SUCCESS,
            _ => ExitCode::FAILURE,
        };
    }
    let machine = argv.iter().any(|v| v == "--json");
    argv.retain(|v| v != "--json");
    let args: Vec<_> = argv.iter().map(String::as_str).collect();
    match run(&args, machine) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if machine {
                eprintln!("{}", json!({"error":err}));
            } else {
                eprintln!("Error: {err}");
            }
            ExitCode::FAILURE
        }
    }
}
