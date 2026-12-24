use super::*;
use crate::control::Acer;

struct Device {
    state: Value,
    writes: Vec<(String,Value)>,
    reads: usize,
    revert: bool,
}

impl Device {
    fn new() -> Self {
        Self {
            state: json!({
                "version":"1.2.2111.3","power":1,"mode":1,"modes":[0,1,4,6],
                "fan":{"mode":0,"custom_fan_data":[{"fan_name":"CPU","fan_custom_speed":60}]},
                "fans":[{"fan_name":"CPU"}], "rpm":{"cpu":0,"gpu":"2145"}
            }),
            writes: vec![], reads:0, revert:false,
        }
    }
}

impl Acer for Device {
    fn call(&mut self, op: &str, value: Value) -> AppResult<Value> {
        if let Some(key) = op.strip_prefix("set-") {
            self.writes.push((op.into(),value.clone()));
            self.state[key] = value;
            return Ok(json!(true));
        }
        if op == "mode" {
            self.reads += 1;
            if self.revert && self.reads == 3 { self.state["mode"] = json!(1); }
        }
        Ok(self.state[op].clone())
    }
}

#[test]
fn help_uses_the_installed_command_name() {
    for flag in ["--help", "-h", "help"] {
        assert_eq!(parse(&[flag], false), Ok(Action::Help));
    }
    let text = render(&Action::Help, &Value::Null);
    assert!(text.contains("Usage: nitrosense "));
    assert!(text.contains("--help"));
    assert!(!text.contains("nitro "));
}

#[test]
fn device_settings_default_to_read_only() {
    for key in device::KEYS {
        assert_eq!(parse(&[key],false),Ok(Action::Device(key.into(),"status".into())));
        for op in ["on","off","status"] {
            assert_eq!(parse(&[key,op],false),Ok(Action::Device(key.into(),op.into())));
        }
        assert!(parse(&[key,"toggle"],false).is_err());
        assert!(parse(&[key,"off","extra"],false).is_err());
    }
    assert_eq!(parse(&["settings"],true),Ok(Action::Settings));
    assert!(parse(&["settings","on"],false).is_err());
}

#[test]
fn keyboard_timeout_checks_the_previous_state() {
    let mut sdk = Device::new();
    assert!(device::keyboard(&mut sdk,"on",|_|{}).is_err());
    sdk.state["backlight"] = json!(1);
    assert_eq!(device::keyboard(&mut sdk,"on",|_|{}).unwrap()["changed"],false);
    assert!(sdk.writes.is_empty());
    assert_eq!(device::keyboard(&mut sdk,"off",|_|{}).unwrap()["enabled"],false);
    assert_eq!(device::keyboard(&mut sdk,"on",|_|{}).unwrap()["timeoutSeconds"],30);
    assert_eq!(sdk.writes,vec![("set-backlight".into(),json!(0)),("set-backlight".into(),json!(1))]);
}

#[test]
fn persistence_commands_are_explicit() {
    assert_eq!(parse(&["persist"], false), Ok(Action::Persist("status".into())));
    for op in ["enable","disable","status","save","apply"] {
        assert_eq!(parse(&["persist",op], false), Ok(Action::Persist(op.into())));
    }
    assert!(parse(&["persist","reset"], false).is_err());
    assert!(parse(&["persist","apply","extra"], false).is_err());
}

#[test]
fn preferences_are_scoped_to_power_and_validated_before_applying() {
    let dir = std::env::temp_dir().join(format!("nitrosense-test-{}-{}",
        std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();
    let mut dev = Device::new();
    persist::remember_at(&dir,&mut dev,Setting::Mode,"performance",|_|{}).unwrap();
    persist::remember_at(&dir,&mut dev,Setting::Fan,"max",|_|{}).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("ac-mode.txt")).unwrap(),"performance");
    assert_eq!(std::fs::read_to_string(dir.join("ac-fan.txt")).unwrap(),"max");
    let mut login = Device::new();
    login.state["power"] = json!(4);
    persist::apply(&dir,&mut login,"battery",|_|{}).unwrap();
    assert!(login.writes.is_empty());
    login.state["power"] = json!(1);
    persist::apply(&dir,&mut login,"ac",|_|{}).unwrap();
    assert_eq!(login.writes.len(),2);
    assert_eq!(login.writes[0].0,"set-mode");
    assert_eq!(login.writes[1].0,"set-fan");
    let mut reverted = Device::new();
    reverted.revert = true;
    assert!(persist::remember_at(&dir,&mut reverted,Setting::Mode,"quiet",|_|{}).is_err());
    assert_eq!(std::fs::read_to_string(dir.join("ac-mode.txt")).unwrap(),"performance");
    std::fs::write(dir.join("ac-fan.txt"),"invalid").unwrap();
    let mut bad = Device::new();
    assert!(persist::apply(&dir,&mut bad,"ac",|_|{}).is_err());
    assert!(bad.writes.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn startup_is_read_only_by_default() {
    for cmd in [&["startup"][..], &["startup", "status"]] {
        assert_eq!(parse(cmd, false), Ok(Action::Startup("status".into())));
    }
    for op in ["disable", "restore"] {
        assert_eq!(parse(&["startup", op], false), Ok(Action::Startup(op.into())));
    }
    assert!(parse(&["startup", "stop"], false).is_err());
    assert!(parse(&["startup", "disable", "all"], false).is_err());
}

#[test]
fn english_commands() {
    assert_eq!(parse(&[],false),Ok(Action::Tui));
    assert_eq!(parse(&[],true),Ok(Action::Status));
    assert_eq!(parse(&["mode","quiet"],false),Ok(Action::Change(Setting::Mode,"quiet".into())));
    for invalid in [&["mode","turbo"][..], &["modo","silencioso"], &["fan","custom"], &["status","extra"]] {
        assert!(parse(invalid,false).is_err());
    }
    assert!(parse(&["tui"],true).is_err());
}

#[test]
fn reads_do_not_write() {
    let mut dev = Device::new();
    let status = control::status(&mut dev).unwrap();
    assert_eq!(status, json!({"service":"1.2.2111.3","power":"ac","mode":"balanced","fan":"auto"}));
    assert_eq!(control::rpm(&mut dev).unwrap(),json!({"cpu":0,"gpu":2145}));
    dev.state["rpm"] = json!({"cpu":1200});
    assert_eq!(control::rpm(&mut dev).unwrap(),json!({"cpu":1200,"gpu":null}));
    assert!(dev.writes.is_empty());
}

#[test]
fn firmware_codes_are_distinct_from_service_ids() {
    for &(code,name) in control::MODES {
        assert_eq!(control::decode_wmi(code<<8).unwrap()["mode"],name);
    }
    assert!(control::decode_wmi(4).is_err());
    assert!(control::decode_wmi(0x010b).is_err());
    assert!(control::decode_wmi(0x0500).is_err());
}

#[test]
fn ac_modes_check_and_skip_repeats() {
    let mut dev = Device::new();
    for target in ["quiet","performance","balanced","balanced"] {
        control::change(&mut dev,Setting::Mode,target, |_| {}).unwrap();
    }
    assert_eq!(dev.writes.iter().map(|(_,v)|v.as_u64().unwrap()).collect::<Vec<_>>(),vec![0,4,1]);
}

#[test]
fn power_and_capabilities() {
    let mut dev = Device::new();
    assert!(control::change(&mut dev,Setting::Mode,"eco", |_| {}).is_err());
    dev.state["power"] = json!(0);
    assert!(control::change(&mut dev,Setting::Mode,"performance", |_| {}).is_err());
    dev.state["modes"] = json!([0,1,4]);
    assert!(control::change(&mut dev,Setting::Mode,"eco", |_| {}).is_err());
    assert!(dev.writes.is_empty());
    dev.state["modes"] = json!(["1","6"]);
    control::change(&mut dev,Setting::Mode,"eco", |_| {}).unwrap();
    assert_eq!(dev.state["mode"],6);
}

#[test]
fn reversion_is_not_retried() {
    let mut dev = Device::new();
    dev.revert = true;
    let err = control::change(&mut dev,Setting::Mode,"performance", |_| {}).unwrap_err();
    assert!(err.contains("balanced"));
    assert_eq!(dev.writes.len(),1);
}

#[test]
fn fan_settings_survive_changes() {
    let mut dev = Device::new();
    let original = dev.state["fan"].clone();
    control::change(&mut dev,Setting::Fan,"max", |_| {}).unwrap();
    assert_eq!(dev.state["fan"]["mode"],1);
    control::change(&mut dev,Setting::Fan,"auto", |_| {}).unwrap();
    assert_eq!(dev.state["fan"],original);
    dev.state["fan"] = json!({"mode":0});
    assert!(control::change(&mut dev,Setting::Fan,"max", |_| {}).is_err());
    assert_eq!(dev.writes.len(),2);
}

#[test]
fn saved_scenarios_are_separate() {
    let file = r#"{"Scenario":{"active":0,"profiles":[{"name":"Jogos","opMode":4,"dcMode":1,"fanControl":{"mode":2}}]}}"#;
    let rows = control::parse_profiles(file).unwrap();
    assert_eq!(rows[0],json!({"active":true,"name":"Jogos","ac":"performance","battery":"balanced","fan":"custom"}));
}
