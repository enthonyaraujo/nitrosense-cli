use super::*;
use crate::control::Acer;

struct Device {
    state: Value,
    writes: Vec<(String, Value)>,
    reads: usize,
    revert: bool,
}

impl Device {
    fn new() -> Self {
        Self {
            state: json!({
                "version":"WMI/ACPI","power":1,"mode":1,"modes":[0,1,4,6],
                "fan":{"mode":0,"custom_fan_data":[{"fan_name":"CPU","fan_custom_speed":60}]},
                "fans":[{"fan_name":"CPU"}], "rpm":{"cpu":0,"gpu":"2145"}
            }),
            writes: vec![],
            reads: 0,
            revert: false,
        }
    }
}

impl Acer for Device {
    fn cancel_performance(&mut self) -> AppResult<()> {
        self.state["recovered"] = json!(true);
        Ok(())
    }
    fn gpu_offset(&mut self) -> AppResult<Option<control::Clocks>> {
        Ok(self.state["gpuOffsetMHz"]
            .as_i64()
            .map(|n| control::Clocks {
                core: n as i32,
                memory: self.state["gpuMemoryOffsetMHz"].as_i64().map(|n| n as i32),
                target: self.state["gpuMemoryTargetMHz"].as_i64().unwrap_or(0) as i32,
            }))
    }

    fn call(&mut self, op: &str, value: Value) -> AppResult<Value> {
        if let Some(key) = op.strip_prefix("set-") {
            if key == "mode" && self.state["simulateGpu"] == true {
                self.state["gpuOffsetMHz"] = json!(if value == 4 { 100 } else { 0 });
            }
            self.writes.push((op.into(), value.clone()));
            self.state[key] = value;
            return Ok(json!(true));
        }
        if op == "mode" {
            self.reads += 1;
            if self.revert && self.reads == 3 {
                self.state["mode"] = json!(1);
            }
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
        assert_eq!(
            parse(&[key], false),
            Ok(Action::Device(key.into(), "status".into()))
        );
        for op in ["on", "off", "status"] {
            assert_eq!(
                parse(&[key, op], false),
                Ok(Action::Device(key.into(), op.into()))
            );
        }
        assert!(parse(&[key, "toggle"], false).is_err());
        assert!(parse(&[key, "off", "extra"], false).is_err());
    }
    assert_eq!(parse(&["settings"], true), Ok(Action::Settings));
    assert!(parse(&["settings", "on"], false).is_err());
}

#[test]
fn keyboard_timeout_checks_the_previous_state() {
    let mut hw = Device::new();
    assert!(device::keyboard(&mut hw, "on", |_| {}).is_err());
    hw.state["backlight"] = json!(1);
    assert_eq!(
        device::keyboard(&mut hw, "on", |_| {}).unwrap()["changed"],
        false
    );
    assert!(hw.writes.is_empty());
    assert_eq!(
        device::keyboard(&mut hw, "off", |_| {}).unwrap()["enabled"],
        false
    );
    assert_eq!(
        device::keyboard(&mut hw, "on", |_| {}).unwrap()["timeoutSeconds"],
        30
    );
    assert_eq!(
        hw.writes,
        vec![
            ("set-backlight".into(), json!(0)),
            ("set-backlight".into(), json!(1))
        ]
    );
}

#[test]
fn persistence_commands_are_explicit() {
    assert_eq!(
        parse(&["persist"], false),
        Ok(Action::Persist("status".into()))
    );
    for op in ["enable", "disable", "status", "save", "apply"] {
        assert_eq!(
            parse(&["persist", op], false),
            Ok(Action::Persist(op.into()))
        );
    }
    assert!(parse(&["persist", "reset"], false).is_err());
    assert!(parse(&["persist", "apply", "extra"], false).is_err());
}

#[test]
fn preferences_are_scoped_to_power_and_validated_before_applying() {
    let dir = std::env::temp_dir().join(format!(
        "nitrosense-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut dev = Device::new();
    persist::remember_at(&dir, &mut dev, Setting::Mode, "performance", |_| {}).unwrap();
    persist::remember_at(&dir, &mut dev, Setting::Fan, "max", |_| {}).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("ac-mode.txt")).unwrap(),
        "performance"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("ac-fan.txt")).unwrap(),
        "max"
    );
    let mut login = Device::new();
    login.state["power"] = json!(4);
    persist::apply(&dir, &mut login, "battery", |_| {}).unwrap();
    assert!(login.writes.is_empty());
    login.state["power"] = json!(1);
    persist::apply(&dir, &mut login, "ac", |_| {}).unwrap();
    assert_eq!(login.writes.len(), 2);
    assert_eq!(login.writes[0].0, "set-mode");
    assert_eq!(login.writes[1].0, "set-fan");
    let mut reverted = Device::new();
    reverted.revert = true;
    assert!(persist::remember_at(&dir, &mut reverted, Setting::Mode, "quiet", |_| {}).is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join("ac-mode.txt")).unwrap(),
        "performance"
    );
    std::fs::write(dir.join("ac-fan.txt"), "invalid").unwrap();
    let mut bad = Device::new();
    bad.state["mode"] = json!(6);
    assert!(persist::apply(&dir, &mut bad, "ac", |_| {}).is_err());
    assert!(bad.writes.is_empty());
    std::fs::write(dir.join("ac-fan.txt"), "auto").unwrap();
    let restored = persist::apply(&dir, &mut bad, "ac", |_| {}).unwrap();
    assert_eq!(restored["mode"], "performance");
    assert_eq!(bad.writes, vec![("set-mode".into(), json!(4))]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn startup_is_read_only_by_default() {
    for cmd in [&["startup"][..], &["startup", "status"]] {
        assert_eq!(parse(cmd, false), Ok(Action::Startup("status".into())));
    }
    for op in ["disable", "restore"] {
        assert_eq!(
            parse(&["startup", op], false),
            Ok(Action::Startup(op.into()))
        );
    }
    assert!(parse(&["startup", "stop"], false).is_err());
    assert!(parse(&["startup", "disable", "all"], false).is_err());
}

#[test]
fn english_commands() {
    assert_eq!(parse(&[], false), Ok(Action::Tui));
    assert_eq!(parse(&[], true), Ok(Action::Status));
    assert_eq!(
        parse(&["mode", "quiet"], false),
        Ok(Action::Change(Setting::Mode, "quiet".into()))
    );
    for invalid in [
        &["mode", "turbo"][..],
        &["modo", "silencioso"],
        &["fan", "custom"],
        &["status", "extra"],
    ] {
        assert!(parse(invalid, false).is_err());
    }
    assert!(parse(&["tui"], true).is_err());
}

#[test]
fn reads_do_not_write() {
    let mut dev = Device::new();
    let status = control::status(&mut dev).unwrap();
    assert_eq!(
        status,
        json!({"service":"WMI/ACPI","power":"ac","mode":"balanced","fan":"auto"})
    );
    assert_eq!(control::rpm(&mut dev).unwrap(), json!({"cpu":0,"gpu":2145}));
    dev.state["rpm"] = json!({"cpu":1200});
    assert_eq!(
        control::rpm(&mut dev).unwrap(),
        json!({"cpu":1200,"gpu":null})
    );
    assert!(dev.writes.is_empty());
}

#[test]
fn firmware_codes_are_distinct_from_mode_ids() {
    for &(code, name) in control::MODES {
        assert_eq!(control::decode_wmi(code << 8).unwrap()["mode"], name);
    }
    assert!(control::decode_wmi(4).is_err());
    assert!(control::decode_wmi(0x010b).is_err());
    assert!(control::decode_wmi(0x0500).is_err());
}

#[test]
fn direct_mode_is_explicit_and_limited_to_profiles() {
    assert_eq!(
        parse(&["mode", "performance", "--wmi"], true),
        Ok(Action::DirectMode("performance".into()))
    );
    assert!(parse(&["mode", "turbo", "--wmi"], false).is_err());
    assert!(parse(&["fan", "max", "--wmi"], false).is_err());
}

#[test]
fn performance_repairs_a_missing_offset_once_and_verifies_exit() {
    let mut dev = Device::new();
    dev.state["mode"] = json!(4);
    dev.state["gpuOffsetMHz"] = json!(0);
    dev.state["simulateGpu"] = json!(true);
    for changed in [true, false] {
        let result = control::change(&mut dev, Setting::Mode, "performance", |_| {}).unwrap();
        assert_eq!(result["changed"], changed);
        assert_eq!(result["gpuOffsetMHz"], 100);
    }
    let exit = control::change(&mut dev, Setting::Mode, "balanced", |_| {}).unwrap();
    assert_eq!(exit["gpuOffsetMHz"], 0);
    assert_eq!(
        dev.writes,
        vec![("set-mode".into(), json!(4)), ("set-mode".into(), json!(1))]
    );
}

#[test]
fn performance_rejects_unexpected_offsets_and_battery() {
    let mut dev = Device::new();
    dev.state["mode"] = json!(4);
    dev.state["gpuOffsetMHz"] = json!(50);
    assert!(control::change(&mut dev, Setting::Mode, "performance", |_| {}).is_err());
    dev.state["power"] = json!(0);
    dev.state["gpuOffsetMHz"] = json!(0);
    assert!(control::change(&mut dev, Setting::Mode, "performance", |_| {}).is_err());
    assert!(dev.writes.is_empty());
}

#[test]
fn memory_mismatch_cancels_performance_even_when_core_is_correct() {
    let mut dev = Device::new();
    dev.state["mode"] = json!(1);
    dev.state["gpuOffsetMHz"] = json!(0);
    dev.state["simulateGpu"] = json!(true);
    dev.state["gpuMemoryTargetMHz"] = json!(200);
    dev.state["gpuMemoryOffsetMHz"] = json!(0);
    assert!(control::change(&mut dev, Setting::Mode, "performance", |_| {}).is_err());
    assert_eq!(dev.state["recovered"], true);
}

#[test]
fn firmware_confirmation_alone_cannot_confirm_the_gpu() {
    for (before, target, offset) in [(1, "performance", 0), (4, "balanced", 100)] {
        let mut dev = Device::new();
        dev.state["mode"] = json!(before);
        dev.state["gpuOffsetMHz"] = json!(offset);
        let err = control::change(&mut dev, Setting::Mode, target, |_| {}).unwrap_err();
        assert!(err.contains("GPU P0"));
        assert_eq!(dev.state["recovered"] == true, target == "performance");
        assert_eq!(dev.writes.len(), 1);
    }
}

#[test]
fn ac_modes_check_and_skip_repeats() {
    let mut dev = Device::new();
    for target in ["quiet", "performance", "balanced", "balanced"] {
        control::change(&mut dev, Setting::Mode, target, |_| {}).unwrap();
    }
    assert_eq!(
        dev.writes
            .iter()
            .map(|(_, v)| v.as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![0, 4, 1]
    );
}

#[test]
fn power_and_capabilities() {
    let mut dev = Device::new();
    assert!(control::change(&mut dev, Setting::Mode, "eco", |_| {}).is_err());
    dev.state["power"] = json!(0);
    assert!(control::change(&mut dev, Setting::Mode, "performance", |_| {}).is_err());
    dev.state["modes"] = json!([0, 1, 4]);
    assert!(control::change(&mut dev, Setting::Mode, "eco", |_| {}).is_err());
    assert!(dev.writes.is_empty());
    dev.state["modes"] = json!(["1", "6"]);
    control::change(&mut dev, Setting::Mode, "eco", |_| {}).unwrap();
    assert_eq!(dev.state["mode"], 6);
}

#[test]
fn reversion_is_not_retried() {
    let mut dev = Device::new();
    dev.revert = true;
    let err = control::change(&mut dev, Setting::Mode, "performance", |_| {}).unwrap_err();
    assert!(err.contains("balanced"));
    assert_eq!(dev.writes.len(), 1);
}

#[test]
fn fan_settings_survive_changes() {
    let mut dev = Device::new();
    let original = dev.state["fan"].clone();
    control::change(&mut dev, Setting::Fan, "max", |_| {}).unwrap();
    assert_eq!(dev.state["fan"]["mode"], 1);
    control::change(&mut dev, Setting::Fan, "auto", |_| {}).unwrap();
    assert_eq!(dev.state["fan"], original);
    dev.state["fan"] = json!({"mode":0});
    assert!(control::change(&mut dev, Setting::Fan, "max", |_| {}).is_err());
    assert_eq!(dev.writes.len(), 2);
}

struct FanMock {
    device: Device,
    reject: bool,
}

impl FanMock {
    fn new() -> Self {
        let mut device = Device::new();
        device.state["fans"] = json!([
            {"fan_name":"GPU","fan_index":0,"fan_custom_min_speed":0,"fan_custom_max_speed":100},
            {"fan_name":"CPU","fan_index":0,"fan_custom_min_speed":0,"fan_custom_max_speed":100}
        ]);
        device.state["fan"]["custom_fan_data"] = json!([
            {"fan_name":"CPU","fan_index":0,"fan_custom_auto":1,"fan_custom_speed":30},
            {"fan_name":"GPU2","fan_index":1,"fan_custom_auto":1,"fan_custom_speed":30},
            {"fan_name":"GPU","fan_index":0,"fan_custom_auto":1,"fan_custom_speed":30}
        ]);
        device.state["rpm"] = json!({"cpu":2000,"gpu":2500});
        Self {
            device,
            reject: false,
        }
    }
}

impl Acer for FanMock {
    fn call(&mut self, op: &str, value: Value) -> control::AppResult<Value> {
        let result = self.device.call(op, value)?;
        if op == "set-fan" {
            let [cpu, gpu] = fan::manual(&self.device.state["fan"]).unwrap();
            self.device.state["rpm"] = json!({"cpu":cpu*80,"gpu":gpu*60});
            if self.reject {
                self.device.state["fan"]["mode"] = json!(0);
            }
        }
        Ok(result)
    }
}

#[test]
fn custom_tunes_each_fan_and_preserves_inactive_rows() {
    assert_eq!(
        parse(&["fan", "custom", "4000"], false),
        Ok(Action::Custom([4000; 2]))
    );
    assert_eq!(
        parse(&["fan", "custom", "4000", "5000"], false),
        Ok(Action::Custom([4000, 5000]))
    );
    assert!(parse(&["fan", "custom", "4000", "4500"], false).is_err());
    for invalid in ["0", "1500", "-1000", "9000", "invalid"] {
        assert!(parse(&["fan", "custom", invalid], false).is_err());
    }
    let mut mock = FanMock::new();
    let unused = mock.device.state["fan"]["custom_fan_data"][1].clone();
    let result = fan::tune(&mut mock, [4000, 5000], "ac", |_| {}).unwrap();
    assert_eq!(result["withinTolerance"], true);
    assert_eq!(result["percent"]["cpu"], 50);
    assert_eq!(result["percent"]["gpu"], 80);
    assert_eq!(result["rpm"]["gpu"], 4800);
    assert_eq!(mock.device.state["fan"]["custom_fan_data"][1], unused);
    let writes = mock.device.writes.len();
    assert!((1..=3).contains(&writes));
    fan::tune(&mut mock, [4000, 5000], "ac", |_| panic!()).unwrap();
    assert_eq!(writes, mock.device.writes.len());
    let mut restored = FanMock::new();
    fan::restore(&mut restored, label(&result, "preference"), |_| {}).unwrap();
    assert_eq!(mock.device.state["fan"], restored.device.state["fan"]);
}

#[test]
fn custom_reports_unreachable_speed_and_stops_on_rejection() {
    let mut mock = FanMock::new();
    let result = fan::tune(&mut mock, [8000; 2], "ac", |_| {}).unwrap();
    assert_eq!(result["withinTolerance"], false);
    assert_eq!(result["rpm"]["gpu"], 6000);
    let mut rejected = FanMock::new();
    rejected.reject = true;
    assert!(fan::tune(&mut rejected, [4000; 2], "ac", |_| {}).is_err());
    assert_eq!(rejected.device.writes.len(), 1);
}

#[test]
fn custom_rejects_invalid_data_before_writing() {
    let mut mock = FanMock::new();
    assert!(fan::restore(&mut mock, "custom 0% 110%", |_| {}).is_err());
    assert!(fan::tune(&mut mock, [4000; 2], "battery", |_| {}).is_err());
    mock.device.state["rpm"]["gpu"] = Value::Null;
    assert!(fan::restore(&mut mock, "custom 40% 50%", |_| panic!()).is_err());
    assert!(fan::tune(&mut mock, [4000; 2], "ac", |_| {}).is_err());
    mock.device.state["rpm"]["gpu"] = json!(2000);
    mock.device.state["fans"][0]["fan_custom_max_speed"] = json!(6500);
    assert!(fan::tune(&mut mock, [4000; 2], "ac", |_| {}).is_err());
    assert!(mock.device.writes.is_empty());
}

#[test]
fn saved_scenarios_are_separate() {
    let file = r#"{"Scenario":{"active":0,"profiles":[{"name":"Jogos","opMode":4,"dcMode":1,"fanControl":{"mode":2}}]}}"#;
    let rows = control::parse_profiles(file).unwrap();
    assert_eq!(
        rows[0],
        json!({"active":true,"name":"Jogos","ac":"performance","battery":"balanced","fan":"custom"})
    );
}
#[test]
fn power_monitor_only_accepts_known_actions() {
    for action in ["start", "stop", "status"] {
        assert_eq!(
            parse(&["power", action], true),
            Ok(Action::Power(action.into()))
        );
    }
    assert!(parse(&["power", "restart"], false).is_err());
    assert!(parse(&["power", "start", "extra"], true).is_err());
}

#[test]
fn native_telemetry_is_read_only() {
    let mut hw = Device::new();
    hw.state["mode"] = json!(4);
    hw.state["gpuOffsetMHz"] = json!(100);
    hw.state["temperatures"] = json!({"cpu":54,"gpu":45});
    let status = control::status(&mut hw).unwrap();
    assert_eq!(status["gpuOffsetMHz"], 100);
    assert_eq!(temperature(&status, "cpu"), "54 °C");
    assert!(hw.writes.is_empty());
}
