//! Acer reports RPM but accepts a percentage per active fan.
//! Match both name and index: the saved layout can include an unused GPU2.
use crate::control::{self, Acer, AppResult};
use serde_json::{json, Value};
use std::time::Duration;

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

fn find(rows: &[Value], name: &str, index: u64) -> AppResult<usize> {
    let mut matches = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row["fan_name"] == name && number(&row["fan_index"]) == Some(index));
    match (matches.next(), matches.next()) {
        (Some((i, _)), None) => Ok(i),
        _ => Err(format!("Missing or ambiguous {name} fan.")),
    }
}

#[derive(Clone, Copy)]
struct Channel {
    row: usize,
    min: u64,
    max: u64,
}

fn channels(caps: &Value, current: &Value) -> AppResult<[Channel; 2]> {
    let supported = caps.as_array().ok_or("Missing Acer fan capabilities.")?;
    let rows = current["custom_fan_data"]
        .as_array()
        .ok_or("Missing fan data.")?;
    let channel = |name| -> AppResult<Channel> {
        let cap = &supported[find(supported, name, 0)?];
        let row = find(rows, name, 0)?;
        let min = number(&cap["fan_custom_min_speed"]).ok_or("Missing minimum fan speed.")?;
        let max = number(&cap["fan_custom_max_speed"]).ok_or("Missing maximum fan speed.")?;
        if min >= max || max > 100 {
            return Err(format!("Unsupported {name} fan limits."));
        }
        Ok(Channel { row, min, max })
    };
    Ok([channel("CPU")?, channel("GPU")?])
}

pub fn manual(fan: &Value) -> Option<[u64; 2]> {
    if number(&fan["mode"])? != 2 {
        return None;
    }
    let rows = fan["custom_fan_data"].as_array()?;
    let read = |name| {
        let row = &rows[find(rows, name, 0).ok()?];
        if number(&row["fan_custom_auto"])? != 0 {
            return None;
        }
        number(&row["fan_custom_speed"]).filter(|&p| p <= 100)
    };
    Some([read("CPU")?, read("GPU")?])
}

fn send(
    hw: &mut impl Acer,
    current: &Value,
    layout: &[Channel; 2],
    speeds: [u64; 2],
    wait: &impl Fn(Duration),
) -> AppResult<Value> {
    let mut rows = current["custom_fan_data"].clone();
    for (fan, percent) in layout.iter().zip(speeds) {
        if !(fan.min..=fan.max).contains(&percent) {
            return Err("Speed outside the Acer fan limits.".into());
        }
        rows[fan.row]["fan_custom_speed"] = json!(percent);
        rows[fan.row]["fan_custom_auto"] = json!(0);
    }
    let mut actual = current.clone();
    if manual(current) != Some(speeds) {
        hw.call("set-fan", json!({"mode":2, "custom_fan_data":rows}))?;
        for ms in [500, 2500] {
            wait(Duration::from_millis(ms));
            actual = hw.get("fan")?;
            if manual(&actual) != Some(speeds) {
                return Err("Acer did not confirm the custom speeds. Check fan status.".into());
            }
        }
    }
    Ok(actual)
}

pub const STEP: u64 = 1000;
pub const LAST: u64 = 8000;
const TOLERANCE: u64 = 250;
pub(crate) const FLOOR: u64 = 30;

pub fn target(s: &str) -> AppResult<u64> {
    s.parse::<u64>()
        .ok()
        .filter(|rpm| (STEP..=LAST).contains(rpm) && rpm % STEP == 0)
        .ok_or_else(|| "Use a target from 1000 to 8000 RPM in steps of 1000.".into())
}

pub fn saved(speeds: [u64; 2]) -> String {
    format!("custom {}% {}%", speeds[0], speeds[1])
}

pub fn parse_saved(value: &str) -> AppResult<[u64; 2]> {
    let bad = "Invalid saved custom fan speeds.";
    let (cpu, gpu) = value
        .strip_prefix("custom ")
        .and_then(|s| s.split_once(' '))
        .ok_or(bad)?;
    let parse = |s: &str| {
        s.strip_suffix('%')?
            .parse::<u64>()
            .ok()
            .filter(|p| (FLOOR..=100).contains(p))
    };
    Ok([parse(cpu).ok_or(bad)?, parse(gpu).ok_or(bad)?])
}

pub fn restore(hw: &mut impl Acer, value: &str, wait: impl Fn(Duration)) -> AppResult<()> {
    let speeds = parse_saved(value)?;
    readings(hw)?;
    let current = hw.get("fan")?;
    let layout = channels(&hw.get("fans")?, &current)?;
    send(hw, &current, &layout, speeds, &wait)?;
    readings(hw)?;
    Ok(())
}

pub(crate) fn readings(hw: &mut impl Acer) -> AppResult<[u64; 2]> {
    let data = control::rpm(hw)?;
    let read = |name: &str| {
        data[name]
            .as_u64()
            .filter(|v| (1..=20000).contains(v))
            .ok_or_else(|| format!("No valid {name} RPM. Check fans or select auto."))
    };
    Ok([read("cpu")?, read("gpu")?])
}

// Estimate a local correction from actual telemetry. Stop at the device limits,
// never retry a rejected command and never install a resident fan controller.
fn adjust(percent: u64, actual: u64, target: u64, fan: Channel) -> u64 {
    if actual.abs_diff(target) <= TOLERANCE {
        return percent;
    }
    let delta = (percent * actual.abs_diff(target) / actual).clamp(1, 20);
    let value = if actual < target {
        percent + delta
    } else {
        percent.saturating_sub(delta)
    };
    value.clamp(fan.min.max(FLOOR), fan.max)
}

pub fn tune(
    hw: &mut impl Acer,
    rpm: [u64; 2],
    supply: &str,
    wait: impl Fn(Duration),
) -> AppResult<Value> {
    for value in rpm {
        target(&value.to_string())?;
    }
    let mut current = hw.get("fan")?;
    if !matches!(number(&current["mode"]), Some(0..=2)) {
        return Err("Unknown fan mode. No change made.".into());
    }
    let caps = hw.get("fans")?;
    let mut layout = channels(&caps, &current)?;
    if layout.iter().any(|c| c.max < FLOOR) {
        return Err("Unsupported fan range.".into());
    }
    let mut measured = readings(hw)?;
    let original = manual(&current);
    let mut percentages = original.unwrap_or([60; 2]);
    for i in 0..2 {
        let fan = layout[i];
        percentages[i] = if original.is_some() {
            adjust(percentages[i], measured[i], rpm[i], fan)
        } else if number(&current["mode"]) == Some(1) {
            adjust(fan.max, measured[i], rpm[i], fan)
        } else {
            // Start from the upper half of the range when leaving automatic control.
            if measured[i] < rpm[i] {
                80
            } else {
                60
            }
        }
        .clamp(fan.min.max(FLOOR), fan.max);
    }

    for attempt in 0..3 {
        if manual(&current) == Some(percentages) {
            break;
        }
        if control::power(&hw.get("power")?)? != supply {
            return Err("Power source changed. Check fan status.".into());
        }
        if attempt != 0 && manual(&hw.get("fan")?) != manual(&current) {
            return Err("External fan change detected. Tuning stopped.".into());
        }
        current = send(hw, &current, &layout, percentages, &wait)?;
        measured = readings(hw)?;
        if attempt == 2 {
            break;
        }
        layout = channels(&caps, &current)?;
        let next = std::array::from_fn(|i| adjust(percentages[i], measured[i], rpm[i], layout[i]));
        if next == percentages {
            break;
        }
        percentages = next;
    }
    let close = measured
        .iter()
        .zip(rpm)
        .all(|(v, t)| v.abs_diff(t) <= TOLERANCE);
    Ok(json!({
        "setting":"fan", "current":"custom", "changed":original!=Some(percentages),
        "targetRpm":{"cpu":rpm[0],"gpu":rpm[1]}, "withinTolerance":close, "preference":saved(percentages),
        "percent":{"cpu":percentages[0],"gpu":percentages[1]},
        "rpm":{"cpu":measured[0],"gpu":measured[1]},
        "message":format!("{} | CPU {}/{} GPU {}/{} RPM",
            if close {"Near target"} else {"Off target"},
            measured[0], rpm[0], measured[1], rpm[1])
    }))
}
