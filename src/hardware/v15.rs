// Restricted V15 backend. Only Performance needs NVML.
use super::{behavior_word, model, supply, Input, Wmi};
use crate::control::{self, AppResult, Setting};
use crate::{persist, power};
use serde_json::{json, Value};
use std::{thread, time::Duration};

pub(super) const INSTANCE: &str = r"ACPI\PNP0C14\APGe_0";

trait Firmware {
    fn power(&self) -> AppResult<&'static str>;
    fn get(&self, method: &str, input: u32) -> AppResult<u64>;
    fn set(&self, method: &str, input: u64) -> AppResult<()>;
}

impl Firmware for Wmi {
    fn power(&self) -> AppResult<&'static str> {
        supply()
    }
    fn get(&self, method: &str, input: u32) -> AppResult<u64> {
        self.gaming(method, Input::Word(input))
    }
    fn set(&self, method: &str, input: u64) -> AppResult<()> {
        if self.gaming(method, Input::Long(input))? != 0 {
            return Err(format!("Unexpected {method} response."));
        }
        Ok(())
    }
}

struct State {
    power: &'static str,
    mode: u64,
    fan: u64,
    percent: [u64; 2],
    rpm: [u64; 2],
    temperatures: [u64; 2],
}

impl State {
    fn read(hw: &impl Firmware) -> AppResult<Self> {
        let power = hw.power()?;
        let mask = hw.get("GetGamingMiscSetting", 10)?;
        if mask != 0x53 {
            return Err(format!("V15: unexpected mode mask {mask:#x}."));
        }
        let mode = hw.get("GetGamingMiscSetting", 11)?;
        if !matches!(mode, 0 | 1 | 4 | 6) {
            return Err("V15: unknown mode.".into());
        }
        let fan = match hw.get("GetGamingFanBehavior", 9)? {
            0x41 => 0,
            0x82 => 1,
            0xc3 => 2,
            _ => return Err("V15: unexpected fan layout.".into()),
        };
        let percent = [
            hw.get("GetGamingFanSpeed", 1)?,
            hw.get("GetGamingFanSpeed", 4)?,
        ];
        if percent.iter().any(|&p| p > 100) {
            return Err("V15: invalid fan channel.".into());
        }
        let sensor = |id| hw.get("GetGamingSysInfo", id).map(|n| n & 0xffff);
        let rpm = [sensor(0x201)?, sensor(0x601)?];
        let temperatures = [sensor(0x101)?, sensor(0xa01)?];
        if rpm.iter().any(|n| *n > 20000) || temperatures.iter().any(|t| !(1..=120).contains(t)) {
            return Err("V15: inconsistent sensor readings.".into());
        }
        if hw.power()? != power {
            return Err("Power changed during V15 check.".into());
        }
        Ok(Self {
            power,
            mode,
            fan,
            percent,
            rpm,
            temperatures,
        })
    }

    fn status(&self) -> Value {
        let mut status = json!({"service":"WMI/ACPI V15","access":"v15-basic","power":self.power,
            "mode":Setting::Mode.name(self.mode),"fan":Setting::Fan.name(self.fan),
            "temperaturesC":{"cpu":self.temperatures[0],"gpu":self.temperatures[1]},
            "rpm":{"cpu":self.rpm[0],"gpu":self.rpm[1]},
            "modeMask":"0x53","persistent":true});
        status["basicFans"] = if self.rpm.contains(&0) {
            json!(["auto", "max"])
        } else {
            json!(["auto", "max", "custom"])
        };
        if self.fan == 2 {
            status["percent"] = json!({"cpu":self.percent[0],"gpu":self.percent[1]});
            status["fanPreference"] = json!(crate::fan::saved(self.percent));
        }
        status
    }
}

#[cfg(test)]
fn apply(
    hw: &impl Firmware,
    kind: Setting,
    target: &str,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    apply_state(hw, State::read(hw)?, kind, target, wait)
}

fn apply_state(
    hw: &impl Firmware,
    state: State,
    kind: Setting,
    target: &str,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    if kind == Setting::Fan && target.starts_with("custom ") {
        manual(hw, state, |fans| crate::fan::restore(fans, target, wait))?;
        return Ok(json!({"setting":"fan","current":"custom","preference":target}));
    }
    let code = kind.code(target)?;
    if !matches!(
        (kind, code),
        (Setting::Mode, 0 | 1 | 6) | (Setting::Fan, 0 | 1)
    ) {
        return Err("V15 basic: use quiet, balanced, eco or fan auto/max.".into());
    }
    let (previous, method, input) = match kind {
        Setting::Mode => {
            if !control::available(state.power, code) {
                return Err(format!(
                    "Cannot use {target} with power source '{}'.",
                    state.power
                ));
            }
            if state.mode == 4 {
                return Err(
                    "Exit Performance in the original controller before changing modes.".into(),
                );
            }
            (state.mode, "SetGamingMiscSetting", 11 | (code << 8))
        }
        Setting::Fan => (state.fan, "SetGamingFanBehavior", behavior_word(code)?),
    };
    if previous != code {
        if hw.get("GetGamingMiscSetting", 11)? != state.mode
            || hw.get("GetGamingFanBehavior", 9)? != [0x41, 0x82, 0xc3][state.fan as usize]
            || hw.power()? != state.power
        {
            return Err("Hardware state changed before V15 write.".into());
        }
        hw.set(method, input)?;
        for ms in [500, 2500] {
            wait(Duration::from_millis(ms));
            let current = State::read(hw)?;
            if current.power != state.power {
                return Err("Power changed after V15 write. Recheck status.".into());
            }
            let actual = if kind == Setting::Mode {
                current.mode
            } else {
                current.fan
            };
            if actual != code {
                return Err("V15 change not confirmed. Recheck status.".into());
            }
            if ms == 2500 && kind == Setting::Fan && code == 1 && current.rpm.contains(&0) {
                return Err("Maximum requested but a fan reports zero RPM. Check cooling.".into());
            }
        }
    }
    Ok(
        json!({"changed":previous!=code,"setting":kind.key(),"previous":kind.name(previous),
        "current":target,"persistent":false,"access":"v15-basic"}),
    )
}

pub(crate) fn with_checked_session(
    op: impl FnOnce(&mut super::Session, &Value) -> AppResult<Value>,
) -> AppResult<Value> {
    let (mut session, report) = open_checked()?;
    op(&mut session, &report)
}

fn open_checked() -> AppResult<(super::Session, Value)> {
    let report = model::detect()?;
    if report["v15"]["metadataMatch"] != true {
        return Err(format!(
            "V15: {}. Run 'nitrosense detect' in an administrator terminal.",
            report["v15"]["blockedBy"]
                .as_str()
                .unwrap_or("unsupported system")
        ));
    }
    let name = model::basic_model()
        .or_else(|| model::require_profile().ok().map(|p| p.model))
        .ok_or("V15 identity unavailable.")?;
    if report["systemProductName"] != name {
        return Err("V15 identity changed.".into());
    }
    Ok((super::Session::connect(name, INSTANCE)?, report))
}

fn with_device(
    op: impl FnOnce(&mut super::Session, &Value) -> AppResult<Value>,
) -> AppResult<Value> {
    with_checked_session(|session, report| {
        let mut result = op(session, report)?;
        result["model"] = report["systemProductName"].clone();
        result["bios"] = report["bios"].clone();
        Ok(result)
    })
}

pub fn check() -> AppResult<Value> {
    probe(false)
}

pub fn diagnostics() -> AppResult<Value> {
    probe(true)
}

fn probe(include_settings: bool) -> AppResult<Value> {
    with_device(|session, report| {
        let state = State::read(&session.wmi)?;
        let mut result = state.status();
        result["performanceTarget"] = report["performanceTarget"].clone();
        let probe = super::Gpu::open(session.model).and_then(|gpu| {
            if report["performanceTarget"]["pci"] != gpu.pci {
                return Err("NVML and Windows disagree about the GPU.".into());
            }
            gpu.sample()?.attach(&mut result);
            gpu.preflight()
        });
        if let Err(e) = &probe {
            result["gpuError"] = json!(e);
        }
        result["controlProfile"] = report["access"].clone();
        if include_settings {
            result["deviceSettings"] = crate::device::read_all(session, Some(report));
        }
        result["basicModes"] = json!(control::MODES
            .iter()
            .filter_map(|&(code, name)| {
                ((code != 4 || probe.is_ok()) && control::available(state.power, code))
                    .then_some(name)
            })
            .collect::<Vec<_>>());
        Ok(result)
    })
}

// Reuse the RPM tuner without giving it access to the full profile or its
// saved settings. The session lock stays held across both channels.
struct ManualFans<'a, H> {
    hw: &'a H,
    expected: State,
    touched: bool,
}

impl<H: Firmware> ManualFans<'_, H> {
    fn check(&self) -> AppResult<State> {
        let now = State::read(self.hw)?;
        if now.power != self.expected.power || now.mode != self.expected.mode {
            return Err("V15: power source or mode changed.".into());
        }
        if now.rpm.contains(&0) {
            return Err("V15: both fans must report positive RPM.".into());
        }
        if now.fan != self.expected.fan || (now.fan == 2 && now.percent != self.expected.percent) {
            return Err("V15: fan behavior or percentages changed unexpectedly.".into());
        }
        Ok(now)
    }

    fn automatic(&self) -> AppResult<()> {
        self.hw.set("SetGamingFanBehavior", behavior_word(0)?)?;
        if self.hw.get("GetGamingFanBehavior", 9)? != 0x41 {
            return Err("Automatic mode not confirmed.".into());
        }
        Ok(())
    }
}

impl<H: Firmware> control::Acer for ManualFans<'_, H> {
    fn call(&mut self, op: &str, value: Value) -> AppResult<Value> {
        match op {
            "fan" => {
                let now = self.check()?;
                super::fan_data(now.fan, now.percent)
            }
            "fans" => Ok(super::fan_limits()),
            "power" => Ok(json!(u8::from(self.hw.power()? == "ac"))),
            "rpm" => {
                let [cpu, gpu] = self.check()?.rpm;
                Ok(json!({"cpu":cpu,"gpu":gpu}))
            }
            "set-fan" => {
                let percent = crate::fan::manual(&value).ok_or("Missing CPU/GPU percentages.")?;
                let words = super::manual_words(percent)?;
                self.check()?;
                self.touched = true;
                self.hw.set("SetGamingFanBehavior", behavior_word(2)?)?;
                for word in words {
                    if self.hw.power()? != self.expected.power
                        || self.hw.get("GetGamingFanBehavior", 9)? != 0xc3
                    {
                        return Err("V15: manual mode or power changed during write.".into());
                    }
                    self.hw.set("SetGamingFanSpeed", word)?;
                }
                self.expected.fan = 2;
                self.expected.percent = percent;
                self.check()?;
                Ok(json!(true))
            }
            _ => Err("Unsupported V15 fan operation.".into()),
        }
    }
}

fn manual<H: Firmware, T>(
    hw: &H,
    expected: State,
    operation: impl FnOnce(&mut ManualFans<'_, H>) -> AppResult<T>,
) -> AppResult<T> {
    let mut fans = ManualFans {
        hw,
        expected,
        touched: false,
    };
    match operation(&mut fans) {
        Err(error) if fans.touched => match fans.automatic() {
            Ok(()) => Err(format!("Automatic fans restored. {error}")),
            Err(reset) => Err(format!(
                "Fan recovery failed: {reset} Original error: {error}"
            )),
        },
        result => result,
    }
}

fn tune_state(
    hw: &impl Firmware,
    state: State,
    targets: [u64; 2],
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    let source = state.power;
    let mut result = manual(hw, state, |fans| {
        crate::fan::tune(fans, targets, source, wait)
    })?;
    result["persistent"] = json!(false);
    result["access"] = json!("v15-basic");
    Ok(result)
}

fn preferences(report: &Value) -> AppResult<std::path::PathBuf> {
    if report["access"] != "v15-basic" {
        return Err("Use the verified control profile on this device.".into());
    }
    persist::basic_dir(
        crate::label(report, "systemProductName"),
        crate::label(report, "bios"),
    )
}

fn check_source(hw: &impl Firmware, expected: &str) -> AppResult<()> {
    if hw.power()? != expected {
        return Err("V15: power source changed. Check status.".into());
    }
    Ok(())
}

fn set_checked(
    session: &mut super::Session,
    report: &Value,
    source: &str,
    kind: Setting,
    target: &str,
) -> AppResult<Value> {
    persist::validate(source, kind, target)?;
    let state = State::read(&session.wmi)?;
    if state.power != source {
        return Err("V15: power source changed before applying preferences.".into());
    }
    let result = if kind == Setting::Mode
        && (target == "performance" || state.mode == 4 || power::owns_offset())
    {
        if target == "performance"
            && report["performanceTarget"]["pci"] != super::Gpu::open(session.model)?.pci
        {
            return Err("NVML and Windows disagree about the GPU.".into());
        }
        check_source(&session.wmi, source)?;
        control::change(session, kind, target, thread::sleep)?
    } else {
        apply_state(&session.wmi, state, kind, target, thread::sleep)?
    };
    check_source(&session.wmi, source)?;
    Ok(result)
}

fn remember(
    kind: Setting,
    target: Option<&str>,
    op: impl FnOnce(&mut super::Session, &Value, State) -> AppResult<Value>,
) -> AppResult<Value> {
    with_device(|session, report| {
        let dir = preferences(report)?;
        let state = State::read(&session.wmi)?;
        let source = state.power;
        if let Some(value) = target {
            persist::validate(source, kind, value)?;
        }
        power::ensure_v15()?;
        let mut result = op(session, report, state)?;
        check_source(&session.wmi, source)?;
        let value = target
            .unwrap_or_else(|| crate::label(&result, "preference"))
            .to_owned();
        persist::save_setting(&dir, source, kind, &value, &mut result)?;
        result["persistent"] = json!(true);
        result["access"] = json!("v15-basic");
        Ok(result)
    })
}

pub fn custom(targets: [u64; 2]) -> AppResult<Value> {
    remember(Setting::Fan, None, |session, _, state| {
        tune_state(&session.wmi, state, targets, thread::sleep)
    })
}

pub fn change(kind: Setting, target: &str) -> AppResult<Value> {
    remember(kind, Some(target), |session, report, state| {
        set_checked(session, report, state.power, kind, target)
    })
}

// --wmi is a one-shot change. It must not replace the saved AC/DC mode.
pub fn direct_mode(target: &str) -> AppResult<Value> {
    with_device(|session, report| {
        if report["access"] != "v15-basic" {
            return Err("Use the verified control profile on this device.".into());
        }
        let source = session.wmi.power()?;
        let mut result = set_checked(session, report, source, Setting::Mode, target)?;
        result["persistent"] = json!(false);
        result["access"] = json!("v15-basic");
        Ok(result)
    })
}

pub fn snapshot() -> AppResult<Value> {
    with_device(|session, report| {
        let dir = preferences(report)?;
        let state = State::read(&session.wmi)?;
        if state.mode == 4 {
            let gpu = super::Gpu::open(session.model)?;
            if !power::owns_offset()
                || report["performanceTarget"]["pci"] != gpu.pci
                || !gpu.sample()?.matches(true)
            {
                return Err("Apply Performance with this CLI before saving it.".into());
            }
        }
        if state.fan == 2 && state.rpm.contains(&0) {
            return Err("V15: both fans must report positive RPM.".into());
        }
        power::ensure_v15()?;
        check_source(&session.wmi, state.power)?;
        persist::save_snapshot(&dir, &state.status())
    })
}

pub(crate) fn restore(dir: &std::path::Path, expected: Option<&str>) -> AppResult<Value> {
    // Retry discovery at login only. No operation that can write is retried.
    let mut opened = open_checked();
    if expected.is_none() {
        for seconds in [2, 5, 10] {
            if opened.is_ok() {
                break;
            }
            thread::sleep(Duration::from_secs(seconds));
            opened = open_checked();
        }
    }
    let (mut session, report) = opened?;
    if preferences(&report)? != dir {
        return Err("V15: preference profile changed.".into());
    }
    let state = State::read(&session.wmi)?;
    if expected.is_some_and(|s| s != state.power) {
        return Err("V15: stale power notification.".into());
    }
    power::ensure_v15()?;
    persist::apply_saved(dir, state.power, Some(state.mode), |kind, target| {
        set_checked(&mut session, &report, state.power, kind, target).map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn tune(hw: &impl Firmware, targets: [u64; 2], wait: impl Fn(Duration)) -> AppResult<Value> {
        tune_state(hw, State::read(hw)?, targets, wait)
    }

    #[test]
    fn v15_saved_manual_restores_percentages_and_recovers_on_interruption() {
        let board = Board::new();
        apply(&board, Setting::Fan, "custom 45% 65%", |_| {}).unwrap();
        assert_eq!(board.percent.get(), [45, 65]);
        assert_eq!(board.writes.get(), 3);
        apply(&board, Setting::Fan, "custom 45% 65%", |_| panic!()).unwrap();
        assert_eq!(board.writes.get(), 3);
        assert!(apply(&board, Setting::Fan, "custom 35% 75%", |_| board
            .power
            .set("battery"))
        .is_err());
        assert_eq!(board.fan.get(), 0x41);
        let stalled = Board {
            rpm: 0,
            ..Board::new()
        };
        assert!(apply(&stalled, Setting::Fan, "custom 45% 65%", |_| panic!()).is_err());
        assert_eq!(stalled.writes.get(), 0);
    }

    #[test]
    fn v15_round_trip_restores_snapshots_without_crossing_sources() {
        let dir = std::env::temp_dir().join(format!("nitrosense-v15-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let board = Board::new();
        board.mode.set(0);
        board.fan.set(0xc3);
        board.percent.set([40, 65]);
        persist::save_snapshot(&dir, &State::read(&board).unwrap().status()).unwrap();
        board.power.set("battery");
        board.mode.set(6);
        board.fan.set(0x41);
        persist::save_snapshot(&dir, &State::read(&board).unwrap().status()).unwrap();
        let restore = || {
            let current = State::read(&board)?;
            persist::apply_saved(&dir, current.power, Some(current.mode), |kind, target| {
                check_source(&board, current.power)?;
                apply(&board, kind, target, |_| {}).map(|_| ())
            })
        };
        board.power.set("ac");
        board.percent.set([50, 50]);
        restore().unwrap();
        assert_eq!(
            (board.mode.get(), board.fan.get(), board.percent.get()),
            (0, 0xc3, [40, 65])
        );
        board.power.set("battery");
        restore().unwrap();
        assert_eq!((board.mode.get(), board.fan.get()), (6, 0x41));
        let writes = board.writes.get();
        restore().unwrap();
        assert_eq!(board.writes.get(), writes);
        persist::write(&dir, "battery-mode.txt", "performance").unwrap();
        assert!(restore().is_err());
        board.power.set("ac");
        persist::write(&dir, "ac-fan.txt", "custom 1% 90%").unwrap();
        assert!(restore().is_err());
        assert_eq!(board.writes.get(), writes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    struct Board {
        power: Cell<&'static str>,
        mode: Cell<u64>,
        fan: Cell<u64>,
        mask: u64,
        rpm: u64,
        writes: Cell<u32>,
        percent: Cell<[u64; 2]>,
        fail_gpu: bool,
        fail_auto: bool,
        stall_gpu: Cell<bool>,
    }

    impl Board {
        fn new() -> Self {
            Self {
                power: Cell::new("ac"),
                mode: Cell::new(1),
                fan: Cell::new(0x41),
                mask: 0x53,
                rpm: 2700,
                writes: Cell::new(0),
                percent: Cell::new([50, 50]),
                fail_gpu: false,
                fail_auto: false,
                stall_gpu: Cell::new(false),
            }
        }
    }

    impl Firmware for Board {
        fn power(&self) -> AppResult<&'static str> {
            Ok(self.power.get())
        }
        fn get(&self, method: &str, input: u32) -> AppResult<u64> {
            Ok(match (method, input) {
                ("GetGamingMiscSetting", 10) => self.mask,
                ("GetGamingMiscSetting", 11) => self.mode.get(),
                ("GetGamingFanBehavior", 9) => self.fan.get(),
                ("GetGamingFanSpeed", 1) => self.percent.get()[0],
                ("GetGamingFanSpeed", 4) => self.percent.get()[1],
                ("GetGamingSysInfo", 0x601) if self.stall_gpu.get() => 0,
                ("GetGamingSysInfo", 0x201) if self.fan.get() == 0xc3 => self.percent.get()[0] * 80,
                ("GetGamingSysInfo", 0x601) if self.fan.get() == 0xc3 => self.percent.get()[1] * 60,
                ("GetGamingSysInfo", 0x201 | 0x601) => self.rpm,
                ("GetGamingSysInfo", 0x101 | 0xa01) => 55,
                _ => panic!("unexpected read {method} {input}"),
            })
        }
        fn set(&self, method: &str, input: u64) -> AppResult<()> {
            self.writes.set(self.writes.get() + 1);
            match (method, input) {
                ("SetGamingMiscSetting", 0xb | 0x10b | 0x60b) => self.mode.set(input >> 8),
                ("SetGamingFanBehavior", 0x410009) if self.fail_auto => {
                    return Err("reset failed".into())
                }
                ("SetGamingFanBehavior", 0x410009 | 0x820009 | 0xc30009) => {
                    self.fan.set(input >> 16)
                }
                ("SetGamingFanSpeed", word) => {
                    assert_eq!(self.fan.get(), 0xc3);
                    assert!((30..=100).contains(&(word >> 8)));
                    let mut values = self.percent.get();
                    match word & 255 {
                        1 => values[0] = word >> 8,
                        4 if self.fail_gpu => return Err("GPU write rejected".into()),
                        4 => values[1] = word >> 8,
                        _ => panic!("wrong fan channel"),
                    }
                    self.percent.set(values);
                }
                _ => panic!("unexpected write {method} {input}"),
            }
            Ok(())
        }
    }

    #[test]
    fn v15_tunes_separate_channels_and_skips_identical_targets() {
        let board = Board::new();
        let result = tune(&board, [4000, 5000], |_| {}).unwrap();
        assert_eq!(result["persistent"], false);
        assert_eq!(result["withinTolerance"], true);
        assert_eq!(result["rpm"], json!({"cpu":4000,"gpu":4800}));
        assert_eq!(board.percent.get(), [50, 80]);
        assert_eq!(board.writes.get(), 9);
        let state = State::read(&board).unwrap().status();
        assert_eq!(state["fanPreference"], "custom 50% 80%");
        assert_eq!(state["percent"], result["percent"]);
        assert_eq!(
            tune(&board, [4000, 5000], |_| panic!()).unwrap()["changed"],
            false
        );
        assert_eq!(board.writes.get(), 9);
        apply(&board, Setting::Fan, "auto", |_| {}).unwrap();
        assert_eq!(board.fan.get(), 0x41);
    }

    #[test]
    fn invalid_targets_and_stalled_channels_block_manual_before_writes() {
        let board = Board::new();
        assert!(tune(&board, [1500, 3000], |_| panic!()).is_err());
        board.stall_gpu.set(true);
        assert!(tune(&board, [4000, 5000], |_| panic!()).is_err());
        assert_eq!(board.writes.get(), 0);
        assert_eq!(
            State::read(&board).unwrap().status()["basicFans"],
            json!(["auto", "max"])
        );
    }

    #[test]
    fn failed_second_channel_reverts_both_or_reports_failed_recovery() {
        for fail_auto in [true, false] {
            let board = Board {
                fail_gpu: true,
                fail_auto,
                ..Board::new()
            };
            let error = tune(&board, [3000, 5000], |_| panic!()).unwrap_err();
            assert!(error.contains("GPU write rejected"));
            assert_eq!(error.contains("Fan recovery failed"), fail_auto);
            assert_eq!(board.fan.get() == 0x41, !fail_auto);
            assert_eq!(board.writes.get(), 4);
        }
    }

    #[test]
    fn v15_reverts_on_late_stall_power_loss_or_wrong_readback() {
        for failure in 0..4 {
            let board = Board::new();
            let error = tune(&board, [4000, 5000], |ms| {
                if ms.as_millis() == 2500 {
                    match failure {
                        0 => board.stall_gpu.set(true),
                        1 => board.power.set("battery"),
                        2 => board.percent.set([55, 55]),
                        _ => board.mode.set(4),
                    }
                }
            })
            .unwrap_err();
            assert!(error.contains("Automatic fans restored"));
            assert_eq!(board.fan.get(), 0x41);
            assert_eq!(board.writes.get(), 4);
        }
    }

    #[test]
    fn v15_respects_floor_and_reports_unreachable_rpm() {
        let board = Board::new();
        board.power.set("battery");
        let result = tune(&board, [1000, 8000], |_| {}).unwrap();
        assert_eq!(board.percent.get(), [30, 100]);
        assert_eq!(result["withinTolerance"], false);
        assert_eq!(board.power.get(), "battery");
    }

    #[test]
    fn restricted_commands_verify_twice_without_saving_or_repeating() {
        let board = Board::new();
        for (supply, kind, name) in [
            ("ac", Setting::Mode, "quiet"),
            ("ac", Setting::Mode, "balanced"),
            ("battery", Setting::Mode, "eco"),
            ("battery", Setting::Fan, "max"),
            ("battery", Setting::Fan, "auto"),
        ] {
            board.power.set(supply);
            let elapsed = Cell::new(Duration::ZERO);
            let value = apply(&board, kind, name, |d| elapsed.set(elapsed.get() + d)).unwrap();
            assert_eq!(elapsed.get(), Duration::from_secs(3));
            assert_eq!(value["persistent"], false);
            assert_eq!(value["current"], name);
            assert_eq!(
                apply(&board, kind, name, |_| panic!()).unwrap()["changed"],
                false
            );
        }
        assert_eq!(board.writes.get(), 5);
    }

    #[test]
    fn mismatched_firmware_and_unsupported_operations_never_write() {
        for board in [
            Board {
                mask: 0x57,
                ..Board::new()
            },
            Board {
                fan: Cell::new(0x42),
                ..Board::new()
            },
            Board {
                rpm: 65535,
                ..Board::new()
            },
            Board {
                mode: Cell::new(5),
                ..Board::new()
            },
        ] {
            assert!(apply(&board, Setting::Fan, "max", |_| panic!()).is_err());
            assert_eq!(board.writes.get(), 0);
        }
        let board = Board::new();
        for (kind, name) in [
            (Setting::Mode, "performance"),
            (Setting::Mode, "eco"),
            (Setting::Fan, "custom"),
        ] {
            assert!(apply(&board, kind, name, |_| panic!()).is_err());
        }
        board.power.set("battery");
        assert!(apply(&board, Setting::Mode, "quiet", |_| panic!()).is_err());
        board.mode.set(4);
        assert!(apply(&board, Setting::Mode, "balanced", |_| panic!()).is_err());
        assert_eq!(board.writes.get(), 0);
    }

    #[test]
    fn power_loss_reversion_and_stalled_fans_never_retry_a_write() {
        let board = Board::new();
        assert!(apply(&board, Setting::Mode, "quiet", |_| board
            .power
            .set("battery"))
        .is_err());
        assert_eq!(board.writes.get(), 1);
        let board = Board::new();
        assert!(
            apply(&board, Setting::Fan, "max", |d| if d.as_millis() == 2500 {
                board.fan.set(0x41)
            })
            .is_err()
        );
        assert_eq!(board.writes.get(), 1);
        let board = Board {
            rpm: 0,
            ..Board::new()
        };
        assert!(apply(&board, Setting::Fan, "max", |_| {}).is_err());
        assert_eq!(board.writes.get(), 1);
    }
}
