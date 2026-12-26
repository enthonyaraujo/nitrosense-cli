use super::{wmi::Input::*, Session};
use crate::control::AppResult;
use serde_json::{json, Value};
use std::{thread, time::Duration};

#[derive(Clone, Copy, PartialEq)]
enum OptionState {
    Battery { enabled: bool, locked: bool },
    Usb { enabled: bool, cutoff: u64 },
}
impl OptionState {
    fn enabled(self) -> bool {
        match self {
            Self::Battery { enabled, .. } | Self::Usb { enabled, .. } => enabled,
        }
    }
    fn check_write(self) -> AppResult<()> {
        match self {
            Self::Battery { locked: true, .. } => {
                Err("Battery calibration is active or unknown.".into())
            }
            Self::Usb { cutoff, .. } if !matches!(cutoff, 10 | 20 | 30) => {
                Err("Cannot preserve unknown USB cutoff.".into())
            }
            _ => Ok(()),
        }
    }
}

fn battery(list: u64, values: &[u8]) -> AppResult<OptionState> {
    if list & 1 == 0 || !matches!(values.first(), Some(0 | 1)) {
        return Err("Unknown battery charging mode.".into());
    }
    Ok(OptionState::Battery {
        enabled: values[0] == 1,
        locked: list & 2 != 0 && values.get(1) != Some(&0),
    })
}
fn usb(word: u64) -> AppResult<OptionState> {
    if word & !0x00ff_ff00 != 0 {
        return Err("Unexpected USB charging response.".into());
    }
    let enabled = match (word >> 8) & 255 {
        15 => true,
        31 => false,
        _ => return Err("Unknown USB charging state.".into()),
    };
    Ok(OptionState::Usb {
        enabled,
        cutoff: (word >> 16) & 255,
    })
}
fn keyboard_word(raw: u64, on: bool) -> AppResult<u64> {
    let brightness = (raw >> 32) & 255;
    if raw & !(0xffff << 32) != 0x80000 || brightness > 100 || !matches!((raw >> 40) & 255, 0 | 30)
    {
        return Err("Unknown keyboard state.".into());
    }
    Ok(0x88402 | brightness << 32 | if on { 30u64 << 40 } else { 0 })
}

impl Session {
    fn apge(&self, code: u32) -> AppResult<u64> {
        self.wmi
            .invoke("APGeAction", "GetFunction", &[("uiInput", Word(code))])?
            .number("uiOutput")
    }
    fn write_apge(&self, value: u64) -> AppResult<()> {
        let response = self
            .wmi
            .invoke("APGeAction", "SetFunction", &[("uiInput", Long(value))])?
            .number("uiOutput")?;
        if response != 0 {
            return Err(format!("APGeAction rejected the command ({response})."));
        }
        Ok(())
    }
    fn keyboard(&self) -> AppResult<u64> {
        let raw = self.apge(0x88401)?;
        keyboard_word(raw, false)?;
        Ok(raw)
    }
    pub(super) fn timeout(&self) -> AppResult<u8> {
        Ok(u8::from((self.keyboard()? >> 40) & 255 == 30))
    }
    pub(super) fn write_timeout(&self, on: bool) -> AppResult<()> {
        let before = self.keyboard()?;
        self.write_apge(keyboard_word(before, on)?)?;
        thread::sleep(Duration::from_millis(150));
        if (self.keyboard()? >> 32) & 255 != (before >> 32) & 255 {
            return Err("Keyboard brightness changed.".into());
        }
        Ok(())
    }
    fn option(&self, key: &str) -> AppResult<OptionState> {
        match key {
            "battery-limit" => {
                let reply = self.wmi.invoke(
                    "BatteryControl",
                    "GetBatteryHealthControlStatus",
                    &[
                        ("uBatteryNo", Byte(1)),
                        ("uFunctionQuery", Byte(1)),
                        ("uReserved", Zeros(2)),
                    ],
                )?;
                if reply.bytes("uReturn")? != [0, 0] {
                    return Err("Battery query rejected.".into());
                }
                battery(
                    reply.number("uFunctionList")?,
                    &reply.bytes("uFunctionStatus")?,
                )
            }
            "usb-charging" => usb(self.apge(4)?),
            _ => Err("Invalid device option.".into()),
        }
    }
    fn write_option(&self, previous: OptionState, on: bool) -> AppResult<()> {
        match previous {
            OptionState::Battery { .. } => {
                let response = self.wmi.invoke(
                    "BatteryControl",
                    "SetBatteryHealthControl",
                    &[
                        ("uBatteryNo", Byte(1)),
                        ("uFunctionMask", Byte(1)),
                        ("uFunctionStatus", Byte(on as u8)),
                        ("uReservedIn", Zeros(5)),
                    ],
                )?;
                if response.number("uReturn")? != 0 {
                    return Err("Battery change rejected.".into());
                }
                Ok(())
            }
            OptionState::Usb { cutoff, .. } => {
                self.write_apge(4 | ((if on { 15 } else { 31 }) << 8) | cutoff << 16)
            }
        }
    }
    pub fn device(&self, key: &str, op: &str) -> AppResult<Value> {
        change_option(
            key,
            op,
            || self.option(key),
            |state, on| self.write_option(state, on),
            thread::sleep,
        )
    }
}

fn change_option(
    key: &str,
    op: &str,
    mut read: impl FnMut() -> AppResult<OptionState>,
    write: impl FnOnce(OptionState, bool) -> AppResult<()>,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    let before = read()?;
    let enabled = match op {
        "status" => before.enabled(),
        "on" => true,
        "off" => false,
        _ => return Err("Invalid operation.".into()),
    };
    let changed = enabled != before.enabled();
    if changed {
        before.check_write()?;
        if read()? != before {
            return Err(format!("{key} changed before write."));
        }
        write(before, enabled)?;
        for ms in [500, 2500] {
            wait(Duration::from_millis(ms));
            let after = read()?;
            if after.enabled() != enabled {
                return Err(format!("{key} change not confirmed."));
            }
            if let (OptionState::Usb { cutoff: a, .. }, OptionState::Usb { cutoff: b, .. }) =
                (before, after)
            {
                if a != b {
                    return Err("USB cutoff changed unexpectedly.".into());
                }
            }
        }
    }
    let mut row = json!({"setting":key,"enabled":enabled,"changed":changed,"writable":before.check_write().is_ok()});
    match before {
        OptionState::Battery { .. } => row["limitPercent"] = json!(if enabled { 80 } else { 100 }),
        OptionState::Usb { cutoff, .. } => {
            row["cutoffPercent"] = json!(matches!(cutoff, 10 | 20 | 30).then_some(cutoff))
        }
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_brightness_and_rejects_unknown_settings() {
        assert_eq!(
            keyboard_word((75 << 32) | 0x80000, true).unwrap(),
            (30 << 40) | (75 << 32) | 0x88402
        );
        for raw in [
            0,
            0x80001,
            0x90000,
            (42 << 40) | 0x80000,
            (101 << 32) | 0x80000,
        ] {
            assert!(keyboard_word(raw, false).is_err());
        }
        assert_eq!(keyboard_word(0x1e0000080000, false).unwrap(), 0x88402);
        assert!(usb(0x1e1f01).is_err());
        assert!(usb(0x011e1f00).is_err());
        assert!(matches!(
            usb(0x1e1f00),
            Ok(OptionState::Usb {
                enabled: false,
                cutoff: 30
            })
        ));
        assert!(usb(0x1e0000).is_err());
        assert!(matches!(
            battery(3, &[1]),
            Ok(OptionState::Battery { locked: true, .. })
        ));
        assert!(battery(1, &[2]).is_err());
    }

    #[test]
    fn refuse_unsafe_changes_and_skip_identical_targets() {
        let never = |_, _| panic!("unexpected write");
        for state in [
            battery(3, &[0, 1]),
            battery(3, &[0]),
            usb(0x1f00),
            usb(0x191f00),
        ] {
            let before = state.unwrap();
            assert_eq!(
                change_option("option", "off", || Ok(before), never, |_| {}).unwrap()["changed"],
                false
            );
            assert!(change_option("option", "on", || Ok(before), never, |_| {}).is_err());
        }
        let mut changed = [battery(3, &[0, 0]), battery(3, &[0, 1])].into_iter();
        assert!(change_option(
            "battery-limit",
            "on",
            || changed.next().unwrap(),
            never,
            |_| {}
        )
        .is_err());
    }

    #[test]
    fn verify_both_readbacks_including_usb_cutoff() {
        for (key, before, after, wrong) in [
            ("usb-charging", usb(0x1e1f00), usb(0x1e0f00), usb(0x140f00)),
            (
                "battery-limit",
                battery(3, &[0, 0]),
                battery(3, &[1, 0]),
                battery(3, &[0, 0]),
            ),
        ] {
            let (before, after, wrong) = (before.unwrap(), after.unwrap(), wrong.unwrap());
            for last in [after, wrong] {
                let mut reads = [before, before, after, last].into_iter();
                let mut wrote = false;
                let result = change_option(
                    key,
                    "on",
                    || Ok(reads.next().unwrap()),
                    |state, on| {
                        assert!(state == before && on);
                        wrote = true;
                        Ok(())
                    },
                    |_| {},
                );
                assert!(wrote && reads.next().is_none());
                assert_eq!(result.is_ok(), last == after);
            }
        }
    }
}
