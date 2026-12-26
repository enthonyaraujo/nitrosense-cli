use crate::control::{Acer, AppResult};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const BRIDGE: &str = concat!(
    include_str!("../acer.cjs"),
    "\n",
    include_str!("bridge.cjs")
);
const NODE: &str = r"C:\Program Files\nodejs\node.exe";
const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";

fn query_wmi(key: &str, op: &str) -> AppResult<Value> {
    let mut child = command(POWERSHELL)
        .env("NITROSENSE_DEVICE_OPTION", key)
        .env("NITROSENSE_DEVICE_ACTION", op)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("device.ps1"),
        ])
        .spawn()
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(12);
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("WMI timed out. Check nitrosense {key}."));
        }
        thread::sleep(Duration::from_millis(30));
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Device query failed.".into());
    }
    let result: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "Invalid WMI response.")?;
    if let Some(error) = result["error"].as_str() {
        return Err(error.into());
    }
    Ok(result)
}

pub fn wmi_settings() -> AppResult<Value> {
    query_wmi("settings", "status")
}

pub fn device_wmi(key: &str, op: &str) -> AppResult<Value> {
    let result = query_wmi(key, op)?;
    if result["setting"] != key || !result["enabled"].is_boolean() {
        return Err("Invalid firmware state.".into());
    }
    Ok(result)
}

pub fn login(operation: &str) -> AppResult<Value> {
    let output = command(POWERSHELL)
        .env("NITROSENSE_LOGIN_ACTION", operation)
        .env(
            "NITROSENSE_LOGIN_EXE",
            std::env::current_exe().map_err(|e| e.to_string())?,
        )
        .env_remove("NITROSENSE_LOGIN_JS")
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

pub struct Session {
    child: Child,
    reader: BufReader<ChildStdout>,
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

impl Session {
    pub fn open() -> AppResult<Self> {
        let mut child = command(NODE)
            .args(["-e", BRIDGE])
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start the Acer SDK bridge with {NODE}: {e}"))?;
        let reader = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, reader })
    }
}

impl Acer for Session {
    fn call(&mut self, op: &str, value: Value) -> AppResult<Value> {
        let stdin = self.child.stdin.as_mut().ok_or("SDK bridge is closed.")?;
        writeln!(stdin, "{}", json!({"op":op,"value":value})).map_err(|e| e.to_string())?;
        let mut line = String::new();
        if self
            .reader
            .read_line(&mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            return Err("Acer SDK bridge disconnected. Check Node.js and NitroSense.".into());
        }
        let response: Value = serde_json::from_str(&line).map_err(|_| "Invalid SDK response.")?;
        if let Some(e) = response["error"].as_str() {
            return Err(e.into());
        }
        response
            .get("result")
            .cloned()
            .ok_or("Missing SDK result.".into())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Let the bridge receive EOF and close the SDK socket normally.
        drop(self.child.stdin.take());
        for _ in 0..20 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const READ_WMI: &str = r#"
$ErrorActionPreference = 'Stop'
$device = Get-WmiObject -Namespace root\WMI -Class AcerGamingFunction | Select-Object -First 1
$result = $device.GetGamingMiscSetting(11)
$fields = @($result.PSBase.Properties | Where-Object { $_.Name -ne 'ReturnValue' })
if ($fields.Count -ne 1 -or $null -eq $fields[0].Value) { throw 'WMI output' }
if ($null -ne $result.ReturnValue -and $result.ReturnValue -ne 0) { throw 'WMI error' }
[uint64]$fields[0].Value
"#;

pub fn hardware() -> AppResult<Value> {
    let mut child = command(POWERSHELL)
        .args(["-NoProfile", "-NonInteractive", "-Command", READ_WMI])
        .spawn()
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(6);
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("WMI timed out.".into());
        }
        thread::sleep(Duration::from_millis(30));
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("WMI unavailable or access denied. Try 'nitrosense status'.".into());
    }
    let raw = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u64>()
        .map_err(|_| "Invalid WMI response.")?;
    crate::control::decode_wmi(raw)
}
