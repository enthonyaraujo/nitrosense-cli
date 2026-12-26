use crate::{control::AppResult, label, service};
use serde_json::{json, Value};

// Catalog evidence is never a source of hardware permissions.
const CATALOG: &str = include_str!("../../docs/nitrosense-models.csv");

pub struct Profile {
    pub model: &'static str,
    board: &'static str,
    bios: &'static str,
    pub instance: &'static str,
}

// Only profiles validated against this backend's complete command set belong here.
const PROFILES: &[Profile] = &[Profile {
    model: "Nitro ANV15-51",
    board: "Sportage_RTH",
    bios: "V1.60",
    instance: r"ACPI\PNP0C14\APGe_0",
}];

struct Identity {
    vendor: String,
    model: String,
    board: String,
    bios: String,
}

impl Identity {
    fn read() -> AppResult<Self> {
        Ok(Self {
            vendor: super::bios("SystemManufacturer")?,
            model: super::bios("SystemProductName")?,
            board: super::bios("BaseBoardProduct")?,
            bios: super::bios("BIOSVersion")?,
        })
    }

    fn profile(&self) -> Option<&'static Profile> {
        PROFILES.iter().find(|p| {
            self.vendor.eq_ignore_ascii_case("Acer")
                && self.model == p.model
                && self.board == p.board
                && self.bios == p.bios
        })
    }
}

pub fn require_profile() -> AppResult<&'static Profile> {
    Identity::read()?.profile().ok_or_else(||
        "This operation requires a fully verified profile. Run 'nitrosense detect' to check access.".into())
}

// NitroSense 5.1.385, AgentService/driver/Nitro ANV15-*.ini.
// All listed graphics deltas are +100 MHz. Memory varies even for one DEV.
struct Platform {
    name: &'static str,
    subsystem: &'static str,
    devices: &'static [(&'static str, i32)],
}

const V15: &[Platform] = &[
    Platform {
        name: "Nitro ANV15-41",
        subsystem: "17581025",
        devices: &[("28A0", 200), ("28A1", 200), ("25AC", 0), ("25AD", 200)],
    },
    Platform {
        name: "Nitro ANV15-42",
        subsystem: "18551025",
        devices: &[("28A1", 0), ("25AC", 0)],
    },
    Platform {
        name: "Nitro ANV15-51",
        subsystem: "171E1025",
        devices: &[("25AC", 0), ("25AD", 200), ("28A1", 200)],
    },
    Platform {
        name: "Nitro ANV15-52",
        subsystem: "18541025",
        devices: &[("25AC", 0), ("25AD", 200), ("28A1", 200)],
    },
];

pub(super) fn memory_target(model: &str, pci: &str) -> Option<i32> {
    let p = V15.iter().find(|p| p.name == model)?;
    p.devices.iter().find_map(|(dev, delta)| {
        (pci == format!(r"PCI\VEN_10DE&DEV_{dev}&SUBSYS_{}", p.subsystem)).then_some(*delta)
    })
}

fn single_nvidia(report: &Value) -> Option<&str> {
    let mut ids = report["displayHardwareIds"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| s.starts_with(r"PCI\VEN_10DE&"));
    let first = ids.next()?;
    ids.next().is_none().then_some(first)
}

fn candidate(id: &Identity) -> Option<&'static Platform> {
    let revision = id.bios.strip_prefix('V')?;
    let (major, minor) = revision.split_once('.')?;
    if !id.vendor.eq_ignore_ascii_case("Acer")
        || id.board.trim().is_empty()
        || (id.model == "Nitro ANV15-51" && id.board != "Sportage_RTH")
        || !matches!(major, "1" | "2")
        || minor.len() != 2
        || !minor.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    V15.iter().find(|p| p.name == id.model)
}

pub fn basic_model() -> Option<&'static str> {
    basic_identity().map(|(name, _)| name)
}

// Both path components come from the fixed model table and validated Vx.yy format.
pub(crate) fn basic_identity() -> Option<(&'static str, String)> {
    let id = Identity::read().ok()?;
    if id.profile().is_some() {
        return None;
    }
    candidate(&id).map(|p| (p.name, id.bios))
}

fn v15_check(report: &Value, id: &Identity) -> Result<(), &'static str> {
    let platform = candidate(id).ok_or("unsupported identity or BIOS format")?;
    if !label(report, "manufacturer").eq_ignore_ascii_case("Acer")
        || report["model"] != id.model
        || report["systemProductName"] != id.model
        || report["board"] != id.board
        || report["bios"] != id.bios
    {
        return Err("inconsistent or missing CIM identity");
    }
    let found = single_nvidia(report).ok_or("expected one NVIDIA GPU")?;
    if memory_target(platform.name, found).is_none() {
        return Err("unrecognized NVIDIA device or subsystem");
    }
    let agent = report["agentHardwareIds"]
        .as_array()
        .ok_or("missing ACPI inventory")?;
    if agent.len() != 1
        || !["1001", "1002", "1101", "1102", "1301", "1302"]
            .iter()
            .any(|sub| agent[0] == format!(r"ACPI\VEN_1025&DEV_165F&SUBSYS_{sub}1025"))
    {
        return Err("unrecognized Acer ACPI device");
    }
    if ["sensors", "modes", "fans"]
        .iter()
        .any(|k| report["interfaceEvidence"][*k] != "match")
    {
        return Err("missing or incompatible AcerGamingFunction");
    }
    Ok(())
}

// The bundled matrix is a fixed eight-column export with no embedded commas.
pub fn models() -> Value {
    let rows: Vec<_> = CATALOG.lines().skip(1).map(|line| {
        let fields: Vec<_> = line.split(',').map(|s| s.trim_matches('"')).collect();
        let name = fields[0];
        json!({
            "model": name,
            "v3Plug": fields[1] == "True",
            "v5Installer": fields[5] == "True",
            "v15Candidate": V15.iter().any(|p|p.name == name),
            "gpuEntries": fields[6].parse::<u32>().expect("bundled GPU count"),
            "verifiedBios": PROFILES.iter().filter(|p| p.model == name).map(|p| p.bios).collect::<Vec<_>>()
        })
    }).collect();
    Value::Array(rows)
}

pub fn list_text(rows: &Value) -> String {
    let mut lines = vec![
        "MODEL              V3 PLUG   V5 LIST   GPU ENTRIES   V15 CHECK  VERIFIED BIOS".to_owned(),
    ];
    for row in rows.as_array().unwrap() {
        let mark = |key: &str| if row[key] == true { "yes" } else { "-" };
        let versions = row["verifiedBios"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        lines.push(format!(
            "{:<19}{:<10}{:<10}{:<14}{:<11}{}",
            label(row, "model"),
            mark("v3Plug"),
            mark("v5Installer"),
            row["gpuEntries"].as_u64().unwrap(),
            mark("v15Candidate"),
            if versions.is_empty() {
                "-".into()
            } else {
                versions.join(", ")
            }
        ));
    }
    lines.push(
        "Catalog entries alone do not enable hardware control. Run 'nitrosense detect'.".into(),
    );
    lines.join("\n")
}

const GAMING: &str = "AcerGamingFunction";
const METHODS: &[(&str, &str, &[&str])] = &[
    ("sensors", GAMING, &["GetGamingSysInfo(UInt32 gmInput, UInt64 gmOutput)"]),
    ("modes", GAMING, &["GetGamingMiscSetting(UInt32 gmInput, UInt64 gmOutput)", "SetGamingMiscSetting(UInt64 gmInput, UInt32 gmOutput)"]),
    ("fans", GAMING, &[
        "GetGamingFanBehavior(UInt32 gmInput, UInt64 gmOutput)",
        "SetGamingFanBehavior(UInt64 gmInput, UInt32 gmOutput)",
        "GetGamingFanSpeed(UInt32 gmInput, UInt64 gmOutput)",
        "SetGamingFanSpeed(UInt64 gmInput, UInt32 gmOutput)",
    ]),
    ("apge", "APGeAction", &["GetFunction(UInt32 uiInput, UInt64 uiOutput)", "SetFunction(UInt64 uiInput, UInt32 uiOutput)"]),
    ("battery", "BatteryControl", &[
        "GetBatteryHealthControlStatus(UInt8 uBatteryNo, UInt8 uFunctionQuery, UInt8Array uReserved, UInt8 uFunctionList, UInt8Array uFunctionStatus, UInt8Array uReturn)",
        "SetBatteryHealthControl(UInt8 uBatteryNo, UInt8 uFunctionMask, UInt8 uFunctionStatus, UInt8Array uReservedIn, UInt16 uReservedOut, UInt16 uReturn)",
    ]),
];

// Compare metadata only. An identical WMI signature cannot establish command semantics.
fn evidence(report: &Value, class: &str, expected: &[&str]) -> &'static str {
    let mut items = report["interfaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["class"] == class);
    let Some(item) = items.next() else {
        return "unknown";
    };
    if items.next().is_some() {
        return "ambiguous";
    }
    let (Some(instances), Some(methods)) =
        (item["instances"].as_array(), item["methods"].as_array())
    else {
        return "unknown";
    };
    match instances.as_slice() {
        [] => "absent",
        [one] if one != super::v15::INSTANCE => "other-instance",
        [_] if expected
            .iter()
            .all(|name| methods.iter().any(|m| m == *name)) =>
        {
            "match"
        }
        [_] => "different",
        _ => "ambiguous",
    }
}

fn classify(mut report: Value, id: Option<&Identity>) -> Value {
    let catalog = models();
    let name = label(&report, "systemProductName").trim();
    let entry = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|row| name.eq_ignore_ascii_case(label(row, "model")));
    let profile = id.and_then(Identity::profile);
    let reason = match id {
        None => "identity-incomplete",
        Some(i) if !i.vendor.eq_ignore_ascii_case("Acer") => "other-vendor",
        Some(_) if profile.is_some() => "verified",
        Some(i)
            if PROFILES
                .iter()
                .any(|p| p.model == i.model && p.board == i.board) =>
        {
            "unverified-bios"
        }
        Some(i) if PROFILES.iter().any(|p| p.model == i.model) => "unverified-board",
        Some(_) if entry.is_some() => "catalog-only",
        _ => "unknown-model",
    };
    report["catalog"] = json!(entry);
    report["access"] = json!(if profile.is_some() {
        "profile"
    } else {
        "inventory-only"
    });
    report["reason"] = json!(reason);
    let plan = id.and_then(candidate).and_then(|p| {
        let pci = single_nvidia(&report)?;
        let ram = memory_target(p.name, pci)?;
        Some(json!({"pci":pci,"coreMHz":100,"memoryMHz":ram,
            "iniKey":if p.name.starts_with("Nitro ANV15-5") {"Extreme"}else{"Performance"}}))
    });
    report["gpuPciMatch"] = json!(id.and_then(candidate).and_then(|_| {
        report["displayHardwareIds"]
            .as_array()?
            .iter()
            .any(|v| v.as_str().is_some_and(|s| s.starts_with(r"PCI\VEN_10DE&")))
            .then_some(plan.is_some())
    }));
    report["performanceTarget"] = json!(plan);
    for &(feature, class, expected) in METHODS {
        report["interfaceEvidence"][feature] = json!(evidence(&report, class, expected));
    }
    if let Some(id) = id.filter(|id| candidate(id).is_some()) {
        let check = v15_check(&report, id);
        report["v15"] = json!({"metadataMatch":check.is_ok(),"blockedBy":check.err()});
        if profile.is_none() && check.is_ok() {
            report["access"] = json!("v15-basic");
            report["reason"] = json!("requires-live-check");
        }
    }
    report
}

pub fn detect() -> AppResult<Value> {
    let report = service::inventory()?;
    if !report.is_object() {
        return Err("Invalid inventory.".into());
    }
    let mut report = classify(report, Identity::read().ok().as_ref());
    if report["v15"]["metadataMatch"] == true {
        report["v15"]["keyboardLayoutMatch"] = json!(super::smbios::keyboard_match());
    }
    Ok(report)
}

pub fn describe(report: &Value, pt: bool) -> String {
    let tr = |en, br| if pt { br } else { en };
    let reason = match label(report, "reason") {
        "unverified-bios" => tr("unverified BIOS", "BIOS sem validação"),
        "unverified-board" => tr("unverified board", "placa sem validação"),
        "catalog-only" => tr("cataloged model", "modelo catalogado"),
        "other-vendor" => tr("other vendor", "outro fabricante"),
        "identity-incomplete" => tr("incomplete identity", "identificação incompleta"),
        _ => tr("unknown model", "modelo desconhecido"),
    };
    let mut lines = vec![
        format!(
            "{}   |   BIOS {}   |   {}",
            label(report, "systemProductName"),
            label(report, "bios"),
            label(report, "board")
        ),
        if report["access"] == "profile" {
            tr(
                "Verified control profile. Driver and device checks still apply.",
                "Perfil validado. Os controles ainda dependem do driver e do dispositivo.",
            )
            .to_string()
        } else if report["access"] == "v15-basic" {
            tr(
                "V15 basic controls require a live check. Run nitrosense v15-check.",
                "Controles básicos V15 sujeitos à leitura ao vivo. Use nitrosense v15-check.",
            )
            .into()
        } else {
            format!(
                "{} ({})",
                tr(
                    "Inventory only. Hardware control disabled.",
                    "Somente diagnóstico. Controles desativados."
                ),
                reason
            )
        },
    ];
    let catalog = &report["catalog"];
    if let Some(ram) = report["performanceTarget"]["memoryMHz"].as_i64() {
        lines.push(format!(
            "{}  GPU +100 MHz  |  VRAM {ram:+} MHz",
            tr("Acer target on AC", "Meta Acer na tomada")
        ));
    }
    if let Some(reason) = report["v15"]["blockedBy"].as_str() {
        lines.push(format!("V15 — {reason}"));
    }
    if catalog.is_object() {
        let mark = |key: &str| {
            if catalog[key] == true {
                tr("yes", "sim")
            } else {
                tr("no", "não")
            }
        };
        lines.push(format!(
            "{}   V3 {}   V5 {}   {} {}",
            tr("Catalog", "Catálogo"),
            mark("v3Plug"),
            mark("v5Installer"),
            tr("GPU entries", "Registros de GPU"),
            catalog["gpuEntries"]
        ));
    }
    if let Some(matches) = report["gpuPciMatch"].as_bool() {
        lines.push(
            if matches {
                tr(
                    "GPU PCI ID matches the profile.",
                    "ID PCI da GPU corresponde ao perfil.",
                )
            } else {
                tr(
                    "GPU outside the verified profile.",
                    "GPU fora do perfil validado.",
                )
            }
            .into(),
        );
    }
    lines.push(
        tr(
            "WMI signatures (no hardware commands sent)",
            "Assinaturas WMI (nenhum comando enviado ao hardware)",
        )
        .into(),
    );
    for (key, title) in [
        ("sensors", tr("Sensors", "Sensores")),
        ("modes", tr("Modes", "Modos")),
        ("fans", tr("Fans", "Ventoinhas")),
        ("apge", "APGeAction"),
        ("battery", tr("Battery", "Bateria")),
    ] {
        let state = label(&report["interfaceEvidence"], key);
        let value = if pt {
            match state {
                "match" => "coincidem",
                "absent" => "sem instância",
                "different" => "diferentes",
                "ambiguous" => "várias instâncias",
                "other-instance" => "outra instância",
                _ => "indisponível",
            }
        } else {
            state
        };
        lines.push(format!("  {title:<16}{value}"));
    }
    if report["issues"]
        .as_array()
        .is_some_and(|items| !items.is_empty())
    {
        lines.push(
            tr(
                "Partial inventory. Check permissions and see detect --json.",
                "Dados parciais. Confira as permissões e use detect --json.",
            )
            .into(),
        );
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local() -> Identity {
        Identity {
            vendor: "Acer".into(),
            model: "Nitro ANV15-51".into(),
            board: "Sportage_RTH".into(),
            bios: "V1.60".into(),
        }
    }

    #[test]
    fn memory_depends_on_both_device_and_subsystem() {
        let mut counts = [0; 2];
        for (suffix, sub, zero, boost) in [
            ("41", "1758", vec!["25AC"], vec!["25AD", "28A0", "28A1"]),
            ("42", "1855", vec!["25AC", "28A1"], vec![]),
            ("51", "171E", vec!["25AC"], vec!["25AD", "28A1"]),
            ("52", "1854", vec!["25AC"], vec!["25AD", "28A1"]),
        ] {
            let name = format!("Nitro ANV15-{suffix}");
            for (dev, value) in zero
                .iter()
                .map(|d| (d, 0))
                .chain(boost.iter().map(|d| (d, 200)))
            {
                let pci = format!(r"PCI\VEN_10DE&DEV_{dev}&SUBSYS_{sub}1025");
                assert_eq!(memory_target(&name, &pci), Some(value));
                assert_eq!(memory_target(&name, &pci.replace("10DE", "8086")), None);
                assert_eq!(memory_target("Nitro ANV16-51", &pci), None);
                counts[usize::from(value == 200)] += 1;
            }
        }
        assert_eq!(counts, [5, 7]);
    }

    #[test]
    fn v15_metadata_matches_twelve_pci_combinations_without_granting_full_access() {
        let mut count = 0;
        for platform in V15 {
            let id = Identity {
                model: platform.name.into(),
                bios: "V1.59".into(),
                ..local()
            };
            assert!(id.profile().is_none());
            for (dev, _) in platform.devices {
                let methods = METHODS
                    .iter()
                    .filter(|(_, class, _)| *class == GAMING)
                    .flat_map(|(_, _, names)| names.iter())
                    .collect::<Vec<_>>();
                let data = json!({
                    "manufacturer":"Acer","model":id.model,"systemProductName":id.model,
                    "bios":id.bios,"board":id.board,
                    "displayHardwareIds":[format!(r"PCI\VEN_10DE&DEV_{dev}&SUBSYS_{}",platform.subsystem)],
                    "agentHardwareIds":[r"ACPI\VEN_1025&DEV_165F&SUBSYS_10021025"],
                    "interfaces":[{"class":GAMING,"instances":[super::super::v15::INSTANCE],"methods":methods}]
                });
                assert_eq!(classify(data.clone(), Some(&id))["access"], "v15-basic");
                let mut devices = data.clone();
                for (_, class, methods) in METHODS.iter().filter(|(_, c, _)| *c != GAMING) {
                    devices["interfaces"].as_array_mut().unwrap().push(json!({
                        "class":class, "instances":[super::super::v15::INSTANCE], "methods":methods
                    }));
                }
                let report = classify(devices, Some(&id));
                for key in ["battery", "apge"] {
                    assert_eq!(report["interfaceEvidence"][key], "match");
                }
                count += 1;
                for key in [
                    "agentHardwareIds",
                    "displayHardwareIds",
                    "model",
                    "board",
                    "bios",
                    "interfaces",
                ] {
                    let mut bad = data.clone();
                    bad[key] = Value::Null;
                    assert_eq!(classify(bad, Some(&id))["access"], "inventory-only");
                }
                let mut bad = data.clone();
                bad["interfaces"][0]["instances"] = json!([r"ACPI\PNP0C14\APGe_1"]);
                assert_eq!(classify(bad, Some(&id))["access"], "inventory-only");
                let mut bad = data;
                bad["interfaces"][0]["methods"][0] = json!("GetGamingSysInfo(UInt64 gmInput)");
                assert_eq!(classify(bad, Some(&id))["access"], "inventory-only");
            }
        }
        assert_eq!(count, 12);
    }

    #[test]
    fn reject_duplicate_classes_and_wrong_device_instances() {
        for &(_, class, methods) in METHODS.iter().filter(|(_, c, _)| *c != GAMING) {
            let mut item = json!({"class":class, "instances":[super::super::v15::INSTANCE], "methods":methods});
            assert_eq!(
                evidence(&json!({"interfaces":[item,item]}), class, methods),
                "ambiguous"
            );
            item["instances"][0] = json!(r"ACPI\PNP0C14\APGe_1");
            assert_eq!(
                evidence(&json!({"interfaces":[item]}), class, methods),
                "other-instance"
            );
            item["instances"][0] = json!(super::super::v15::INSTANCE);
            item["methods"].as_array_mut().unwrap().pop();
            assert_eq!(
                evidence(&json!({"interfaces":[item]}), class, methods),
                "different"
            );
        }
    }

    #[test]
    fn v15_identity_rejects_placeholder_revisions_and_similar_names() {
        for bios in ["", "V1", "1.60", "V1.60beta", "V1.6x", "V9.00"] {
            assert!(candidate(&Identity {
                bios: bios.into(),
                ..local()
            })
            .is_none());
        }
        for model in ["Nitro ANV15-5", "Nitro ANV15-51x", "Nitro ANV16-41"] {
            assert!(candidate(&Identity {
                model: model.into(),
                ..local()
            })
            .is_none());
        }
    }

    #[test]
    fn catalog_covers_both_generations_without_granting_access() {
        let catalog = models();
        let rows = catalog.as_array().unwrap();
        assert_eq!(rows.len(), 60);
        let mut names = std::collections::HashSet::new();
        for row in rows {
            assert!(names.insert(label(row, "model")));
            let id = Identity {
                model: label(row, "model").into(),
                ..local()
            };
            assert_eq!(id.profile().is_some(), id.model == "Nitro ANV15-51");
        }
        assert_eq!(rows.iter().filter(|row| row["v3Plug"] == true).count(), 28);
        assert_eq!(
            rows.iter().filter(|row| row["v5Installer"] == true).count(),
            31
        );
        assert_eq!(
            rows.iter()
                .map(|row| row["gpuEntries"].as_u64().unwrap())
                .sum::<u64>(),
            95
        );
    }

    #[test]
    fn exact_identity_required_even_with_matching_interfaces() {
        for (id, why) in [
            (
                Identity {
                    bios: "V1.61".into(),
                    ..local()
                },
                "unverified-bios",
            ),
            (
                Identity {
                    board: "Other".into(),
                    ..local()
                },
                "unverified-board",
            ),
            (
                Identity {
                    vendor: "Other".into(),
                    ..local()
                },
                "other-vendor",
            ),
            (
                Identity {
                    model: "Nitro ANV15-52".into(),
                    ..local()
                },
                "catalog-only",
            ),
            (
                Identity {
                    model: "Nitro AN515-58".into(),
                    ..local()
                },
                "catalog-only",
            ),
            (
                Identity {
                    model: "Nitro ANV15-5".into(),
                    ..local()
                },
                "unknown-model",
            ),
        ] {
            let report = classify(
                json!({"systemProductName":id.model,
                "interfaces":[{"class":GAMING,"instances":[PROFILES[0].instance],"methods":METHODS[0].2}]}),
                Some(&id),
            );
            assert_eq!(report["interfaceEvidence"]["sensors"], "match");
            assert_eq!(report["access"], "inventory-only");
            assert_eq!(report["reason"], why);
        }
        assert_eq!(classify(json!({}), None)["access"], "inventory-only");
    }

    #[test]
    fn gpu_match_requires_one_nvidia_and_correct_subsystem() {
        let gpu = r"PCI\VEN_10DE&DEV_25AC&SUBSYS_171E1025";
        let check = |ids: Value| classify(json!({"displayHardwareIds":ids}), Some(&local()));
        assert_eq!(check(json!([gpu]))["gpuPciMatch"], true);
        assert_eq!(check(json!([gpu, gpu]))["gpuPciMatch"], false);
        assert_eq!(
            check(json!([r"PCI\VEN_10DE&DEV_25AC&SUBSYS_18541025"]))["gpuPciMatch"],
            false
        );
        assert!(check(json!([]))["gpuPciMatch"].is_null());
    }

    #[test]
    fn missing_and_ambiguous_wmi_data_stay_distinct() {
        let state = |instances: Value| {
            evidence(
                &json!({"interfaces":[{"class":GAMING,"methods":[],"instances":instances}]}),
                GAMING,
                METHODS[0].2,
            )
        };
        assert_eq!(state(Value::Null), "unknown");
        assert_eq!(state(json!([])), "absent");
        assert_eq!(state(json!(["other"])), "other-instance");
        assert_eq!(state(json!(["one", "two"])), "ambiguous");
        assert_eq!(state(json!([PROFILES[0].instance])), "different");
    }

    #[test]
    fn inventory_commands_are_read_only() {
        use crate::{parse, Action};
        assert_eq!(parse(&["models"], false), Ok(Action::Models));
        assert_eq!(parse(&["detect"], true), Ok(Action::Detect));
        assert!(parse(&["detect", "apply"], false).is_err());
        assert!(parse(&["models", "enable"], true).is_err());
    }
}
