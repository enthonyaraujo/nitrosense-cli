use crate::control::{self, AppResult, Setting};
pub use crate::hardware::Session;
use serde_json::Value;
use std::process::{Command, Stdio};
use std::thread;

const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";

pub fn hardware() -> AppResult<Value> {
    control::decode_wmi(Session::open()?.mode()? << 8)
}

pub fn direct_mode(target: &str) -> AppResult<Value> {
    control::change(&mut Session::open()?, Setting::Mode, target, thread::sleep)
}

pub fn login(operation: &str) -> AppResult<Value> {
    let output = command(POWERSHELL)
        .env("NITROSENSE_LOGIN_ACTION", operation)
        .env(
            "NITROSENSE_LOGIN_EXE",
            std::env::current_exe().map_err(|e| e.to_string())?,
        )
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("login.ps1"),
        ])
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .lines()
            .next()
            .unwrap_or("Cannot verify login shortcut.")
            .to_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid shortcut response.".into())
}

pub fn startup(operation: &str) -> AppResult<Value> {
    let output = command(POWERSHELL)
        .env("NITROSENSE_STARTUP_ACTION", operation)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("startup.ps1"),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Startup check failed. Run 'nitrosense startup status' to verify.".into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid startup response.".into())
}

fn command(path: &str) -> Command {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}
