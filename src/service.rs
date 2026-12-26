use crate::control::{self, AppResult, Setting};
pub use crate::hardware::Session;
use serde_json::Value;
use std::process::{Command, Stdio};
use std::thread;

const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";

pub fn inventory() -> AppResult<Value> {
    let output = command(POWERSHELL)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("../tools/inventory-nitro.ps1"),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Windows inventory failed. Check Windows PowerShell and CIM access.".into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid Windows inventory response.".into())
}

pub fn hardware() -> AppResult<Value> {
    if crate::model::basic_model().is_some() {
        let state = crate::v15::check()?;
        return control::decode_wmi(Setting::Mode.code(crate::label(&state, "mode"))? << 8);
    }
    control::decode_wmi(Session::open()?.mode()? << 8)
}

pub fn direct_mode(target: &str) -> AppResult<Value> {
    if crate::model::basic_model().is_some() {
        return crate::v15::change(Setting::Mode, target);
    }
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

// Only the dashboard and the opt-in login shortcut may request interactive UAC.
// Normal CLI and JSON calls always stay in the caller's security context.
pub fn request_admin(login: bool) -> AppResult<bool> {
    use std::{
        os::windows::ffi::OsStrExt,
        ptr::{null, null_mut},
    };
    #[cfg_attr(target_env = "gnu", link(name = "winapi_shell32"))]
    #[cfg_attr(not(target_env = "gnu"), link(name = "shell32"))]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    if unsafe { IsUserAnAdmin() } != 0 {
        return Ok(false);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let args = if login { "persist apply" } else { "tui" };
    let result = unsafe {
        winapi::um::shellapi::ShellExecuteW(
            null_mut(),
            wide("runas").as_ptr(),
            path.as_ptr(),
            wide(args).as_ptr(),
            null(),
            if login { 0 } else { 1 },
        )
    };
    if (result as isize) <= 32 {
        return Err("Administrator approval required for hardware access.".into());
    }
    Ok(true)
}
