// Restricted V15 backend. Only Performance needs NVML and the power monitor.
use super::{behavior_word, model, supply, Input, Wmi};
use crate::control::{self, AppResult, Setting};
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
        for channel in [1, 4] {
            if hw.get("GetGamingFanSpeed", channel)? > 100 {
                return Err("V15: invalid fan channel.".into());
            }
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
            rpm,
            temperatures,
        })
    }

    fn status(&self) -> Value {
        json!({"service":"WMI/ACPI V15","access":"v15-basic","power":self.power,
            "mode":Setting::Mode.name(self.mode),"fan":Setting::Fan.name(self.fan),
            "temperaturesC":{"cpu":self.temperatures[0],"gpu":self.temperatures[1]},
            "rpm":{"cpu":self.rpm[0],"gpu":self.rpm[1]},
            "modeMask":"0x53","persistent":false})
    }
}

fn apply(
    hw: &impl Firmware,
    kind: Setting,
    target: &str,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    let code = kind.code(target)?;
    if !matches!(
        (kind, code),
        (Setting::Mode, 0 | 1 | 6) | (Setting::Fan, 0 | 1)
    ) {
        return Err("V15 basic: use quiet, balanced, eco or fan auto/max.".into());
    }
    let state = State::read(hw)?;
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

fn with_device(
    op: impl FnOnce(&mut super::Session, &Value) -> AppResult<Value>,
) -> AppResult<Value> {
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
    let mut session = super::Session::connect(name, INSTANCE)?;
    let mut result = op(&mut session, &report)?;
    result["model"] = report["systemProductName"].clone();
    result["bios"] = report["bios"].clone();
    Ok(result)
}

pub fn check() -> AppResult<Value> {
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
        result["basicModes"] = json!(control::MODES
            .iter()
            .filter_map(|&(code, name)| {
                ((code != 4 || probe.is_ok()) && control::available(state.power, code))
                    .then_some(name)
            })
            .collect::<Vec<_>>());
        result["basicFans"] = json!(["auto", "max"]);
        Ok(result)
    })
}

pub fn change(kind: Setting, target: &str) -> AppResult<Value> {
    with_device(|session, report| {
        if report["access"] != "v15-basic" {
            return Err("Use the verified control profile on this device.".into());
        }
        if kind == Setting::Mode {
            let state = State::read(&session.wmi)?;
            if target == "performance" || state.mode == 4 || crate::power::owns_offset() {
                if target == "performance"
                    && report["performanceTarget"]["pci"] != super::Gpu::open(session.model)?.pci
                {
                    return Err("NVML and Windows disagree about the GPU.".into());
                }
                let mut result = control::change(session, kind, target, thread::sleep)?;
                result["persistent"] = json!(false);
                result["access"] = json!("v15-basic");
                return Ok(result);
            }
        }
        apply(&session.wmi, kind, target, thread::sleep)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Board {
        power: Cell<&'static str>,
        mode: Cell<u64>,
        fan: Cell<u64>,
        mask: u64,
        rpm: u64,
        writes: Cell<u32>,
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
                ("GetGamingFanSpeed", 1 | 4) => 50,
                ("GetGamingSysInfo", 0x201 | 0x601) => self.rpm,
                ("GetGamingSysInfo", 0x101 | 0xa01) => 55,
                _ => panic!("unexpected read {method} {input}"),
            })
        }
        fn set(&self, method: &str, input: u64) -> AppResult<()> {
            self.writes.set(self.writes.get() + 1);
            match (method, input) {
                ("SetGamingMiscSetting", 0xb | 0x10b | 0x60b) => self.mode.set(input >> 8),
                ("SetGamingFanBehavior", 0x410009 | 0x820009) => self.fan.set(input >> 16),
                _ => panic!("unexpected write {method} {input}"),
            }
            Ok(())
        }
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
