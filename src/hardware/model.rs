use crate::{control::AppResult, label, service};
use serde_json::{json, Value};

// Catalog evidence is never a source of hardware permissions.
const CATALOG: &str = include_str!("../../docs/nitrosense-models.csv");

pub struct Profile {
    pub model: &'static str,
    board: &'static str,
    bios: &'static str,
    pub instance: &'static str,
    pub gpu: (u32, u32),
}

// Only profiles validated against this backend's complete command set belong here.
const PROFILES: &[Profile] = &[Profile {
    model: "Nitro ANV15-51",
    board: "Sportage_RTH",
    bios: "V1.60",
    instance: r"ACPI\PNP0C14\APGe_0",
    gpu: (0x25ac10de, 0x171e1025),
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
        "No verified control profile for this system. Run 'nitrosense detect' for read-only diagnostics.".into())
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
            "gpuEntries": fields[6].parse::<u32>().expect("bundled GPU count"),
            "verifiedBios": PROFILES.iter().filter(|p| p.model == name).map(|p| p.bios).collect::<Vec<_>>()
        })
    }).collect();
    Value::Array(rows)
}

pub fn list_text(rows: &Value) -> String {
    let mut lines =
        vec!["MODEL              V3 PLUG   V5 LIST   GPU ENTRIES   VERIFIED BIOS".to_owned()];
    for row in rows.as_array().unwrap() {
        let mark = |key: &str| if row[key] == true { "yes" } else { "-" };
        let versions = row["verifiedBios"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        lines.push(format!(
            "{:<19}{:<10}{:<10}{:<14}{}",
            label(row, "model"),
            mark("v3Plug"),
            mark("v5Installer"),
            row["gpuEntries"].as_u64().unwrap(),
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
    let Some(item) = report["interfaces"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["class"] == class))
    else {
        return "unknown";
    };
    let (Some(instances), Some(methods)) =
        (item["instances"].as_array(), item["methods"].as_array())
    else {
        return "unknown";
    };
    match instances.as_slice() {
        [] => "absent",
        [one] if one == "other" => "other-instance",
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
    report["gpuPciMatch"] = json!(profile.and_then(|p| {
        let devices = report["displayHardwareIds"].as_array()?;
        let mut nvidia = devices
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| s.starts_with(r"PCI\VEN_10DE&"));
        let first = nvidia.next()?;
        let expected = format!(
            r"PCI\VEN_{:04X}&DEV_{:04X}&SUBSYS_{:08X}",
            p.gpu.0 & 0xffff,
            p.gpu.0 >> 16,
            p.gpu.1
        );
        Some(first == expected && nvidia.next().is_none())
    }));
    for &(feature, class, expected) in METHODS {
        report["interfaceEvidence"][feature] = json!(evidence(&report, class, expected));
    }
    report
}

pub fn detect() -> AppResult<Value> {
    let report = service::inventory()?;
    if !report.is_object() {
        return Err("Invalid inventory.".into());
    }
    Ok(classify(report, Identity::read().ok().as_ref()))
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
