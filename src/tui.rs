use crate::{
    control::{self, AppResult, Setting},
    label, render,
    service::{self, Session},
    speed, Action,
};
use crate::{device, fan};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor as Fg},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use serde_json::Value;
use std::io::{self, stdout, Write};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const ORANGE: Color = Color::Rgb {
    r: 255,
    g: 125,
    b: 57,
};
const MUTED: Color = Color::Rgb {
    r: 145,
    g: 158,
    b: 175,
};
const OPTIONS: [(Setting, &str); 6] = [
    (Setting::Mode, "quiet"),
    (Setting::Mode, "balanced"),
    (Setting::Mode, "performance"),
    (Setting::Mode, "eco"),
    (Setting::Fan, "auto"),
    (Setting::Fan, "max"),
];
const CUSTOM: usize = OPTIONS.len();

fn slider(target: u64) -> String {
    let pos = target / fan::STEP;
    let mut track = String::new();
    for i in 1..=fan::LAST / fan::STEP {
        track.push_str(if i < pos {
            "==="
        } else if i == pos {
            "=O="
        } else {
            "---"
        });
    }
    format!("<{track}> {target:4} RPM")
}

struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(stdout(), ResetColor, Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

enum Snapshot {
    Performance(Value, Value),
    Settings(Value),
}

fn read_page(devices: bool, basic: bool) -> AppResult<Snapshot> {
    if devices {
        return Ok(Snapshot::Settings(device::settings()));
    }
    if basic {
        let mut state = crate::v15::check()?;
        let speeds = state["rpm"].take();
        return Ok(Snapshot::Performance(state, speeds));
    }
    let mut hw = Session::open()?;
    let state = control::status(&mut hw)?;
    let speeds = control::rpm(&mut hw).unwrap_or_default();
    Ok(Snapshot::Performance(state, speeds))
}

#[derive(Default)]
struct Page {
    task: Option<JoinHandle<AppResult<Snapshot>>>,
    updated: Option<Instant>,
    failed: bool,
}

impl Page {
    fn fresh(&self, devices: bool) -> bool {
        let ttl = if devices && !self.failed { 30 } else { 3 };
        self.updated
            .is_some_and(|t| t.elapsed() < Duration::from_secs(ttl))
    }
}

#[derive(Default)]
struct Dashboard {
    basic: bool,
    model: &'static str,
    pt: bool,
    targets: Option<[u64; 2]>,
    pages: [Page; 2],
    device_page: bool,
    settings: Value,
    state: Value,
    speeds: Value,
    firmware: String,
    selected: usize,
    message: String,
    failed: bool,
}

fn gpu_hint(state: &Value) -> String {
    if state["mode"] != "performance" || state["power"] != "ac" {
        return String::new();
    }
    match state["gpuOffsetMHz"].as_i64() {
        Some(_) => crate::clock_text(state),
        None => "GPU P0: reading unavailable".into(),
    }
}

impl Dashboard {
    fn tr<'a>(&self, text: &'a str) -> &'a str {
        if !self.pt {
            return text;
        }
        match text {
            "Manual control requires two positive RPM readings." => {
                "Controle manual exige duas rotações positivas."
            }
            "V15: both fans must report positive RPM." => {
                "As duas ventoinhas devem indicar RPM positivo."
            }
            "Hardware busy. Try again." => "Hardware ocupado. Tente novamente.",
            "Power monitor is stopping. Try again." => {
                "O monitor está encerrando. Tente novamente."
            }
            "Stop the older power monitor with 'nitrosense power stop' and retry."
            | "Stop the older power monitor before applying Performance." => {
                "Monitor antigo. Execute nitrosense power stop e tente de novo."
            }
            "Mode unavailable on this power source." => "Modo indisponível nesta fonte de energia.",
            "AC disconnected during performance change." => {
                "Fonte desconectada durante a ativação de Desempenho."
            }
            "Power source changed. Check status and retry."
            | "V15: power source changed. Check status."
            | "V15: power source changed before applying preferences."
            | "Power changed during V15 check." => {
                "A fonte mudou. Pressione R antes de tentar de novo."
            }
            "Battery calibration is active or unknown." => {
                "Calibração da bateria ativa ou desconhecida."
            }
            "Cannot preserve unknown USB cutoff." => {
                "Limite de corte USB desconhecido. Alteração bloqueada."
            }
            "V15: unrecognized keyboard layout." => {
                "Teclado não reconhecido. Temporizador indisponível."
            }
            "NVIDIA NVML is unavailable." => "NVML indisponível. Verifique o driver NVIDIA.",
            "NVIDIA denied access. Use an administrator terminal." => {
                "Acesso negado pela NVIDIA. Execute como administrador."
            }
            "Existing GPU offsets are not owned by this monitor."
            | "Exit the external overclock before switching modes." => {
                "Desative o overclock externo antes de mudar o modo."
            }
            "V15: mode and fans are saved per power source." => {
                "V15: modo e ventoinhas salvos por fonte de energia."
            }

            "read only" => "só leitura",
            "Setting unavailable or read only. Press R to refresh." => {
                "Ajuste indisponível ou só leitura. R para atualizar."
            }
            "quiet" => "silencioso",
            "balanced" => "equilibrado",
            "performance" => "desempenho",
            "auto" => "automático",
            "max" => "máximo",
            "custom" => "manual",
            "battery" => "bateria",
            "AC" => "tomada",
            "BATTERY" => "BATERIA",
            "on" => "ligado",
            "off" => "desligado",
            "loading..." => "carregando...",
            "unavailable" => "indisponível",
            "UNAVAILABLE" => "INDISPONÍVEL",
            "* current" => "* atual",
            "BATTERY CHARGE LIMIT" => "LIMITE DE CARGA DA BATERIA",
            "KEYBOARD BACKLIGHT" => "ILUMINAÇÃO DO TECLADO",
            "POWER-OFF USB CHARGING" => "CARGA USB COM O PC DESLIGADO",
            "On    Limit to 80%" => "Sim   Limitar a 80%",
            "Off   Allow full charge" => "Não   Permitir carga completa",
            "On    Turn off after 30 seconds" => "Sim   Apagar após 30 segundos",
            "Off   Disable the 30-second timeout" => "Não   Manter a luz acesa",
            "On    Supply power while off" => "Sim   Alimentar USB com o PC desligado",
            "Off   Stop power-off charging" => "Não   Cortar energia ao desligar",
            "Resize to 60 x 20 or larger. Q quits." => "Amplie para 60 x 20 ou mais. Q sai.",
            "N I T R O   /   S E N S E                DEVICE SETTINGS" => {
                "N I T R O   /   S E N S E                    DISPOSITIVO"
            }
            "Unavailable? Check 'nitrosense settings' for details." => {
                "Indisponível? Consulte 'nitrosense settings'."
            }
            "Up/Down or 1-6  Select     Enter  Apply     R  Refresh" => {
                "↑/↓ ou 1-6  Selecionar    Enter  Aplicar    R  Atualizar"
            }
            "Up/Down or 1-8  Select     Enter  Apply     R  Refresh" => {
                "↑/↓ ou 1-8  Selecionar    Enter  Aplicar    R  Atualizar"
            }
            "Tab  Performance    L  Language    Q  Quit" => {
                "Tab  Desempenho    L  Idioma    Q  Sair"
            }
            "Tab  Devices   W  Firmware   L  Language   Q  Quit" => {
                "Tab  Dispositivo   W  Firmware   L  Idioma   Q  Sair"
            }
            "    PERFORMANCE MODE" => "    MODO DE DESEMPENHO",
            "    FAN CONTROL" => "    CONTROLE DAS VENTOINHAS",
            "Left/Right  +/-1000 RPM target     Enter  Apply both" => {
                "←/→  Ajustar em 1000 RPM    Enter  Aplicar ambos"
            }
            "GPU P0: reading unavailable" => "GPU P0: leitura indisponível",
            "Refreshing readings..." => "Atualizando leituras...",
            "Reading device..." => "Lendo dispositivo...",
            "Some readings unavailable. Press R to retry." => {
                "Leituras indisponíveis. Pressione R para tentar de novo."
            }
            "Recent readings. Press R to refresh." => {
                "Leituras recentes. Pressione R para atualizar."
            }
            "Device reader stopped." => "A leitura do dispositivo foi interrompida.",
            "Some settings could not be read." => "Não foi possível ler algumas configurações.",
            "Device settings updated." => "Configurações atualizadas.",
            "Hardware readings updated." => "Leituras do hardware atualizadas.",
            "Reading firmware..." => "Lendo firmware...",
            "Tuning fans... up to 3 checks of 3 seconds each." => {
                "Ajustando ventoinhas... até 3 verificações de 3 s."
            }
            "Applying and checking..." => "Aplicando e verificando...",
            "Could not save language." => "Não foi possível salvar o idioma.",
            "WMI unavailable." => "WMI indisponível.",
            "ac" => "tomada",
            "Fan speeds unavailable." => "Rotações indisponíveis.",
            "Device query failed." => "Falha ao consultar o dispositivo.",
            "Invalid firmware state." => "Estado do firmware inválido.",
            "Missing fan control data. No change made." => {
                "Faltam dados de controle. Nenhuma alteração feita."
            }
            _ => text,
        }
    }

    fn status_text(&self) -> String {
        let text = self.tr(&self.message);
        if !self.pt {
            return text.into();
        }
        for (prefix, translated) in [
            ("Near target", "Próximo do alvo"),
            ("Off target", "Fora do alvo"),
            ("mode ", "Modo "),
            ("fan ", "Ventoinha "),
            ("Firmware", "Firmware"),
            ("mode:", "Modo:"),
            ("fan:", "Ventoinha:"),
            ("battery-limit:", "Limite de carga:"),
            ("backlight-timeout:", "Luz do teclado:"),
            ("usb-charging:", "Carga USB:"),
        ] {
            if let Some(rest) = text.strip_prefix(prefix) {
                let mut result = format!("{translated}{rest}")
                    .replace("Verified after 3 s.", "Confirmado em 3 s.")
                    .replace(" is already ", " já está em ")
                    .replace("Saved for ac.", "Salvo para tomada.")
                    .replace("Saved for battery.", "Salvo para bateria.")
                    .replace("Current session only.", "Sem salvar.")
                    .replace("Read only.", "Somente leitura.")
                    .replace("no 30 s timeout", "sem temporizador")
                    .replace("unknown cutoff", "limite desconhecido")
                    .replace("cutoff ", "limite ");
                for key in [
                    "quiet",
                    "balanced",
                    "performance",
                    "auto",
                    "max",
                    "custom",
                    "on",
                    "off",
                ] {
                    result = result
                        .replace(&format!(" {key} "), &format!(" {} ", self.tr(key)))
                        .replace(&format!(" {key}."), &format!(" {}.", self.tr(key)));
                }
                return result;
            }
        }
        if let Some((mode, supply)) = text
            .strip_prefix("Cannot use ")
            .and_then(|s| s.split_once(" with power source '"))
        {
            let power = supply.trim_end_matches("'.");
            return format!("Modo {} indisponível na {}.", self.tr(mode), self.tr(power));
        }
        text.into()
    }

    fn custom_selected(&self) -> bool {
        !self.device_page && self.selected >= CUSTOM
    }

    fn manual_available(&self) -> bool {
        if self.basic {
            self.state["basicFans"]
                .as_array()
                .is_some_and(|modes| modes.iter().any(|m| m == "custom"))
        } else {
            ["cpu", "gpu"].iter().all(|key| {
                self.speeds[*key]
                    .as_u64()
                    .is_some_and(|n| (1..=20000).contains(&n))
            })
        }
    }

    fn fan_targets(&self) -> [u64; 2] {
        self.targets.unwrap_or_else(|| {
            ["cpu", "gpu"].map(|key| {
                let current = self.speeds[key]
                    .as_u64()
                    .filter(|v| (1..=20000).contains(v))
                    .unwrap_or(4000);
                (current.div_ceil(fan::STEP) * fan::STEP).min(fan::LAST)
            })
        })
    }

    fn navigate(&mut self, code: KeyCode) {
        let count = if self.device_page {
            device::KEYS.len() * 2
        } else if !self.manual_available() {
            OPTIONS.len()
        } else {
            CUSTOM + 2
        };
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.selected = (self.selected + count - 1) % count,
            KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1) % count,
            KeyCode::Char(c @ '1'..='8') => {
                let i = c as usize - '1' as usize;
                if i < count {
                    self.selected = i;
                }
            }
            KeyCode::Left | KeyCode::Right if self.custom_selected() => {
                let mut targets = self.fan_targets();
                let i = self.selected - CUSTOM;
                let value = targets[i];
                targets[i] = if code == KeyCode::Right {
                    (value + fan::STEP).min(fan::LAST)
                } else {
                    value.saturating_sub(fan::STEP).max(fan::STEP)
                };
                self.targets = Some(targets);
            }
            _ => (),
        }
    }

    fn request(&mut self, devices: bool, force: bool) {
        let page = &mut self.pages[devices as usize];
        if page.task.is_some() || (!force && page.fresh(devices)) {
            return;
        }
        let basic = self.basic;
        page.task = Some(thread::spawn(move || read_page(devices, basic)));
    }

    fn show_page(&mut self, force: bool) {
        let devices = self.device_page;
        self.request(devices, force);
        let page = &self.pages[devices as usize];
        self.failed = page.task.is_none() && page.failed;
        self.message = if page.task.is_some() {
            if page.updated.is_some() {
                "Refreshing readings..."
            } else {
                "Reading device..."
            }
        } else if page.failed {
            "Some readings unavailable. Press R to retry."
        } else {
            "Recent readings. Press R to refresh."
        }
        .into();
    }

    fn switch_page(&mut self) {
        self.device_page = !self.device_page;
        self.selected = 0;
        self.show_page(false);
    }

    fn finish(&mut self, devices: bool) {
        let page = &mut self.pages[devices as usize];
        let Some(task) = page.task.take() else { return };
        let result = task
            .join()
            .unwrap_or_else(|_| Err("Device reader stopped.".into()));
        page.updated = Some(Instant::now());
        let message = match result {
            Ok(Snapshot::Settings(rows)) => {
                self.settings = rows;
                if device::KEYS
                    .iter()
                    .any(|k| self.settings[*k]["error"].is_string())
                {
                    Err("Some settings could not be read.".into())
                } else {
                    Ok("Device settings updated.".into())
                }
            }
            Ok(Snapshot::Performance(state, speeds)) => {
                self.state = state;
                self.speeds = speeds;
                self.firmware.clear();
                Ok("Hardware readings updated.".into())
            }
            Err(error) => {
                if devices {
                    self.settings = Value::Null;
                } else {
                    self.state = Value::Null;
                    self.speeds = Value::Null;
                    self.firmware.clear();
                }
                Err(error)
            }
        };
        page.failed = message.is_err();
        if self.custom_selected() && !self.manual_available() {
            self.selected = 4;
        }
        if self.device_page == devices {
            self.report(message);
        }
    }

    fn collect_ready(&mut self) -> bool {
        let mut changed = false;
        for devices in [false, true] {
            if self.pages[devices as usize]
                .task
                .as_ref()
                .is_some_and(JoinHandle::is_finished)
            {
                self.finish(devices);
                if !devices && self.pages[1].updated.is_none() && self.pages[1].task.is_none() {
                    self.request(true, false);
                }
                changed |= self.device_page == devices;
            }
        }
        changed
    }

    fn apply(&mut self) -> AppResult<String> {
        if self.custom_selected() && !self.manual_available() {
            return Err("Manual control requires two positive RPM readings.".into());
        }
        if self.basic && !self.device_page {
            if self.state["access"] != "v15-basic" {
                return Err("Some readings unavailable. Press R to retry.".into());
            }
            let (action, result) = if self.custom_selected() {
                let rpm = self.fan_targets();
                self.targets = Some(rpm);
                (Action::Custom(rpm), crate::v15::custom(rpm))
            } else {
                let (kind, target) = OPTIONS[self.selected];
                (
                    Action::Change(kind, target.into()),
                    crate::v15::change(kind, target),
                )
            };
            self.state = Value::Null;
            self.speeds = Value::Null;
            self.firmware.clear();
            let updated = crate::v15::check();
            if let Ok(mut state) = updated {
                self.speeds = state["rpm"].take();
                self.state = state;
            }
            if self.custom_selected() && !self.manual_available() {
                self.selected = 4;
            }
            let response = result?;
            if self.state.is_null() {
                return Err("Some readings unavailable. Press R to retry.".into());
            }
            return Ok(render(&action, &response));
        }
        if self.device_page {
            let key = device::KEYS[self.selected / 2];
            if !self.settings[key]["enabled"].is_boolean()
                || self.settings[key]["writable"] == false
            {
                return Err("Setting unavailable or read only. Press R to refresh.".into());
            }
            let op = if self.selected % 2 == 0 { "on" } else { "off" };
            let response = device::execute(key, op);
            self.settings[key] = match &response {
                Ok(row) => row.clone(),
                Err(error) => serde_json::json!({"setting":key,"error":error}),
            };
            return response.map(|v| device::describe(&v));
        }
        let mut hw = Session::open()?;
        let (action, result) = if self.custom_selected() {
            let target = self.fan_targets();
            self.targets = Some(target);
            (
                Action::Custom(target),
                crate::persist::custom(&mut hw, target),
            )
        } else {
            let (kind, target) = OPTIONS[self.selected];
            (
                Action::Change(kind, target.into()),
                crate::persist::remember(&mut hw, kind, target),
            )
        };
        self.state = control::status(&mut hw).unwrap_or_default();
        self.speeds = control::rpm(&mut hw).unwrap_or_default();
        self.firmware.clear();
        if self.custom_selected() && !self.manual_available() {
            self.selected = 4;
        }
        Ok(render(&action, &result?))
    }

    fn report(&mut self, result: AppResult<String>) {
        self.failed = result.is_err();
        self.message = result.unwrap_or_else(|e| e);
    }

    fn draw(&self) -> io::Result<()> {
        let mut out = stdout().lock();
        let (width, height) = terminal::size()?;
        let left = width.saturating_sub(72) / 2;
        let top = height.saturating_sub(21) / 2;
        queue!(out, Clear(ClearType::All))?;
        let mut row = |y: u16, color: Color, line: &str| -> io::Result<()> {
            let text: String = self
                .tr(line)
                .chars()
                .filter(|c| !c.is_control())
                .take(width.saturating_sub(left + 1) as usize)
                .collect();
            queue!(out, MoveTo(left, top + y), Fg(color), Print(text))
        };
        if width < 60 || height < 20 {
            row(0, ORANGE, "Resize to 60 x 20 or larger. Q quits.")?;
        } else if self.device_page {
            row(
                0,
                ORANGE,
                "N I T R O   /   S E N S E                DEVICE SETTINGS",
            )?;
            row(
                1,
                MUTED,
                "----------------------------------------------------------",
            )?;
            let titles = [
                "BATTERY CHARGE LIMIT",
                "KEYBOARD BACKLIGHT",
                "POWER-OFF USB CHARGING",
            ];
            let labels = [
                "On    Limit to 80%",
                "Off   Allow full charge",
                "On    Turn off after 30 seconds",
                "Off   Disable the 30-second timeout",
                "On    Supply power while off",
                "Off   Stop power-off charging",
            ];
            for (index, key) in device::KEYS.iter().enumerate() {
                let y = 2 + 4 * index as u16;
                let active = self.settings[*key]["enabled"].as_bool();
                let locked = self.settings[*key]["writable"] == false;
                let state = match active {
                    Some(_) if locked => "read only",
                    Some(true) => "on",
                    Some(false) => "off",
                    None if self.pages[1].task.is_some() => "loading...",
                    None => "unavailable",
                };
                row(
                    y,
                    MUTED,
                    &format!("    {:<36} {}", self.tr(titles[index]), self.tr(state)),
                )?;
                for offset in 0..2 {
                    let i = index * 2 + offset;
                    let selected = self.selected == i;
                    let current = active == Some(offset == 0);
                    let color = if locked || active.is_none() {
                        MUTED
                    } else if selected {
                        ORANGE
                    } else if current {
                        Color::Green
                    } else {
                        Color::White
                    };
                    row(
                        y + 1 + offset as u16,
                        color,
                        &format!(
                            " {}  {}   {:<39} {}",
                            if selected { ">" } else { " " },
                            i + 1,
                            self.tr(labels[i]),
                            if current { "*" } else { "" }
                        ),
                    )?;
                }
            }
            row(
                14,
                MUTED,
                "----------------------------------------------------------",
            )?;
            row(
                15,
                if self.failed { Color::Red } else { Color::Cyan },
                &self.status_text(),
            )?;
            row(
                16,
                MUTED,
                "Unavailable? Check 'nitrosense settings' for details.",
            )?;
            row(
                18,
                Color::White,
                "Up/Down or 1-6  Select     Enter  Apply     R  Refresh",
            )?;
            row(19, MUTED, "Tab  Performance    L  Language    Q  Quit")?;
        } else {
            let s = &self.state;
            row(
                0,
                ORANGE,
                &format!(
                    "N I T R O   /   S E N S E  {:>29}",
                    self.model.trim_start_matches("Nitro ")
                ),
            )?;
            row(
                1,
                MUTED,
                "----------------------------------------------------------",
            )?;
            row(
                2,
                Color::White,
                &format!(
                    "{} {:<12} {} {:<12} {} {}",
                    if self.pt { "Fonte" } else { "Power" },
                    self.tr(&label(s, "power").to_uppercase()),
                    if self.pt { "Modo" } else { "Mode" },
                    self.tr(label(s, "mode")),
                    if self.pt { "Vent." } else { "Fan" },
                    self.tr(label(s, "fan"))
                ),
            )?;
            row(
                3,
                Color::White,
                &format!(
                    "CPU    {:<12} GPU   {:<14} WMI  {}",
                    speed(&self.speeds, "cpu"),
                    speed(&self.speeds, "gpu"),
                    if self.firmware.is_empty() {
                        "--"
                    } else {
                        self.tr(&self.firmware)
                    }
                ),
            )?;
            row(
                4,
                MUTED,
                &format!(
                    "CPU    {:<12} GPU   {:<14} ACPI",
                    crate::temperature(s, "cpu"),
                    crate::temperature(s, "gpu")
                ),
            )?;
            row(5, MUTED, "    PERFORMANCE MODE")?;
            row(10, MUTED, "    FAN CONTROL")?;
            let options = OPTIONS.as_slice();
            for (i, (kind, name)) in options.iter().enumerate() {
                let selected = i == self.selected;
                let active = label(s, kind.key()) == *name;
                let note = if active {
                    "* current"
                } else if *name == "eco" {
                    "battery"
                } else if *name == "performance" || *name == "quiet" {
                    "AC"
                } else {
                    ""
                };
                let color = if selected {
                    ORANGE
                } else if active {
                    Color::Green
                } else {
                    Color::White
                };
                row(
                    if *kind == Setting::Fan {
                        11 + (i + 2 - options.len()) as u16
                    } else {
                        6 + i as u16
                    },
                    color,
                    &format!(
                        " {}  {}   {:<18} {}",
                        if selected { ">" } else { " " },
                        i + 1,
                        self.tr(name),
                        self.tr(note)
                    ),
                )?;
            }
            let custom = self.custom_selected();
            let targets = self.fan_targets();
            let manual = self.manual_available();
            if !manual && !s.is_null() {
                row(
                    13,
                    MUTED,
                    "Manual control requires two positive RPM readings.",
                )?;
            }
            for (i, name) in ["CPU", "GPU"].iter().enumerate().filter(|_| manual) {
                let selected = self.selected == CUSTOM + i;
                let color = if selected {
                    ORANGE
                } else if label(s, "fan") == "custom" {
                    Color::Green
                } else {
                    Color::White
                };
                row(
                    13 + i as u16,
                    color,
                    &format!(
                        " {}  {}   {} {}  {}",
                        if selected { ">" } else { " " },
                        7 + i,
                        self.tr("custom"),
                        name,
                        slider(targets[i])
                    ),
                )?;
            }
            row(
                16,
                if self.failed { Color::Red } else { Color::Cyan },
                &self.status_text(),
            )?;
            let gpu = gpu_hint(s);
            row(
                17,
                MUTED,
                if custom {
                    "Left/Right  +/-1000 RPM target     Enter  Apply both"
                } else if self.basic && gpu.is_empty() {
                    "V15: mode and fans are saved per power source."
                } else {
                    &gpu
                },
            )?;
            row(
                18,
                Color::White,
                if !manual {
                    "Up/Down or 1-6  Select     Enter  Apply     R  Refresh"
                } else {
                    "Up/Down or 1-8  Select     Enter  Apply     R  Refresh"
                },
            )?;
            row(
                19,
                MUTED,
                "Tab  Devices   W  Firmware   L  Language   Q  Quit",
            )?;
        }
        queue!(out, ResetColor)?;
        out.flush()
    }
}

pub fn inventory() -> io::Result<()> {
    let pt = crate::persist::portuguese();
    terminal::enable_raw_mode()?;
    let _guard = Screen;
    execute!(stdout(), EnterAlternateScreen, Hide)?;
    loop {
        execute!(
            stdout(),
            Clear(ClearType::All),
            MoveTo(0, 0),
            Fg(ORANGE),
            Print("N I T R O   /   S E N S E"),
            ResetColor,
            MoveTo(0, 2),
            Print(if pt {
                "Lendo interfaces..."
            } else {
                "Reading interfaces..."
            })
        )?;
        let report = crate::model::detect()
            .map(|v| crate::model::describe(&v, pt))
            .unwrap_or_else(|e| e);
        execute!(
            stdout(),
            MoveTo(0, 2),
            Clear(ClearType::FromCursorDown),
            Print(report.replace('\n', "\r\n")),
            Print("\r\n\r\nnitrosense detect --json\r\n"),
            Print(if pt {
                "R  Atualizar    Q  Sair"
            } else {
                "R  Refresh    Q  Quit"
            })
        )?;
        loop {
            if let Event::Key(k) = event::read()? {
                if k.kind != KeyEventKind::Press {
                    continue;
                }
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q' | 'Q') => return Ok(()),
                    KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Ok(())
                    }
                    KeyCode::Char('r' | 'R') => break,
                    _ => (),
                }
            }
        }
    }
}

pub fn run(model: &'static str, basic: bool) -> io::Result<()> {
    terminal::enable_raw_mode()?;
    let _guard = Screen;
    execute!(stdout(), EnterAlternateScreen, Hide)?;
    let mut ui = Dashboard {
        model,
        basic,
        pt: crate::persist::portuguese(),
        ..Dashboard::default()
    };
    ui.show_page(false);
    loop {
        ui.draw()?;
        // Sleep in the terminal event loop. Only use a timeout while a read is outstanding.
        while ui.pages.iter().any(|p| p.task.is_some()) {
            if ui.collect_ready() {
                ui.draw()?;
            }
            if !ui.pages.iter().any(|p| p.task.is_some()) || event::poll(Duration::from_millis(32))?
            {
                break;
            }
        }
        let code = match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                    break;
                }
                k.code
            }
            _ => continue,
        };
        if matches!(code, KeyCode::Esc | KeyCode::Char('q' | 'Q')) {
            break;
        }
        let (width, height) = terminal::size()?;
        if (width < 60 || height < 20) && code == KeyCode::Enter {
            continue;
        }
        match code {
            KeyCode::Char('l' | 'L') => {
                ui.pt = !ui.pt;
                if crate::persist::save_language(ui.pt).is_err() {
                    ui.report(Err("Could not save language.".into()));
                }
            }
            KeyCode::Tab | KeyCode::BackTab => ui.switch_page(),
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Char('k' | 'j' | '1'..='8') => ui.navigate(code),
            KeyCode::Char('r' | 'R') => ui.show_page(true),
            KeyCode::Enter | KeyCode::Char('w' | 'W')
                if code == KeyCode::Enter || !ui.device_page =>
            {
                ui.failed = false;
                ui.message = if code != KeyCode::Enter {
                    "Reading firmware..."
                } else if ui.custom_selected() {
                    "Tuning fans... up to 3 checks of 3 seconds each."
                } else {
                    "Applying and checking..."
                }
                .into();
                ui.draw()?;
                // Consume any older snapshot before applying, never after the verified write.
                let selected = ui.selected;
                ui.finish(ui.device_page);
                if code == KeyCode::Enter && ui.selected != selected {
                    continue;
                }
                let result = if code == KeyCode::Enter {
                    let response = ui.apply();
                    if response.is_err() {
                        ui.pages[ui.device_page as usize].updated = None;
                    }
                    response
                } else {
                    ui.firmware.clear();
                    service::hardware().map(|v| {
                        ui.firmware = label(&v, "mode").into();
                        render(&Action::Hardware, &v)
                    })
                };
                ui.report(result);
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn basic_dashboard_requires_fan_telemetry_for_custom_controls() {
        let mut ui = Dashboard {
            basic: true,
            ..Default::default()
        };
        ui.navigate(KeyCode::Up);
        assert_eq!(OPTIONS[ui.selected], (Setting::Fan, "max"));
        ui.navigate(KeyCode::Char('7'));
        assert!(!ui.custom_selected());
        ui.state = json!({"basicFans":["auto","max","custom"]});
        ui.navigate(KeyCode::Char('7'));
        assert!(ui.custom_selected());
        ui.navigate(KeyCode::Right);
        ui.navigate(KeyCode::Char('8'));
        ui.navigate(KeyCode::Left);
        assert_eq!(ui.fan_targets(), [5000, 3000]);
        assert!(ui.apply().is_err());
        ui.pages[1].updated = Some(Instant::now());
        ui.switch_page();
        assert!(ui.device_page);
        assert!(OPTIONS.contains(&(Setting::Mode, "performance")));
        assert!(ui.apply().is_err());
        ui.settings = json!({"battery-limit":{"enabled":false,"writable":false}});
        assert!(ui.apply().unwrap_err().contains("read only"));
        ui.navigate(KeyCode::Char('6'));
        assert_eq!(ui.selected, 5);
        assert!(ui.apply().is_err());
    }

    #[test]
    fn gpu_hint_only_shows_measured_offset_in_performance_on_ac() {
        for mode in ["balanced", "quiet", "eco", "performance"] {
            for power in ["battery", "ac"] {
                let mut state = json!({"mode":mode,"power":power,"gpuOffsetMHz":100});
                if mode == "performance" && power == "ac" {
                    assert_eq!(gpu_hint(&state), "GPU P0: +100 MHz");
                    state["gpuMemoryOffsetMHz"] = json!(200);
                    assert_eq!(gpu_hint(&state), "GPU P0: +100 MHz  |  VRAM P0: +200 MHz");
                    state["gpuMemoryOffsetMHz"] = Value::Null;
                    state["gpuOffsetMHz"] = json!(0);
                    assert_eq!(gpu_hint(&state), "GPU P0: +0 MHz");
                    state["gpuOffsetMHz"] = Value::Null;
                    assert_eq!(gpu_hint(&state), "GPU P0: reading unavailable");
                } else {
                    assert!(gpu_hint(&state).is_empty());
                }
            }
        }
    }
    use std::sync::mpsc;

    #[test]
    fn full_dashboard_blocks_manual_on_missing_or_invalid_rpm() {
        for rpm in [Value::Null, json!(0), json!(20001)] {
            let mut ui = Dashboard {
                speeds: json!({"cpu":3500,"gpu":rpm}),
                ..Dashboard::default()
            };
            ui.navigate(KeyCode::Char('7'));
            assert!(!ui.custom_selected());
            ui.selected = CUSTOM;
            assert!(ui.apply().unwrap_err().contains("positive RPM"));
        }
    }

    #[test]
    fn portuguese_feedback_covers_monitor_errors_and_read_only_settings() {
        let mut ui = Dashboard {
            pt: true,
            ..Dashboard::default()
        };
        ui.message = "Mode unavailable on this power source.".into();
        assert_eq!(
            ui.status_text(),
            "Modo indisponível nesta fonte de energia."
        );
        ui.message = "Power monitor is stopping. Try again.".into();
        assert!(ui.status_text().contains("encerrando"));
        ui.message = "usb-charging: off (unknown cutoff) | Read only.".into();
        assert_eq!(
            ui.status_text(),
            "Carga USB: desligado (limite desconhecido) | Somente leitura."
        );
    }

    #[test]
    fn language_switch_preserves_dashboard_state() {
        let mut ui = Dashboard {
            selected: CUSTOM,
            targets: Some([3000, 4000]),
            message: "mode is already balanced. Saved for battery.".into(),
            ..Dashboard::default()
        };
        ui.pt = true;
        assert_eq!(ui.tr("BATTERY CHARGE LIMIT"), "LIMITE DE CARGA DA BATERIA");
        assert_eq!(
            ui.status_text(),
            "Modo já está em equilibrado. Salvo para bateria."
        );
        ui.pt = false;
        assert_eq!(ui.status_text(), ui.message);
        assert!(ui.custom_selected());
        assert_eq!(ui.fan_targets(), [3000, 4000]);
    }

    #[test]
    fn custom_slider_has_one_thousand_rpm_steps_and_respects_page_bounds() {
        let mut ui = Dashboard {
            speeds: json!({"cpu": 2910, "gpu": 4500}),
            ..Dashboard::default()
        };
        ui.navigate(KeyCode::Char('7'));
        assert!(ui.custom_selected());
        assert_eq!(ui.fan_targets(), [3000, 5000]);
        ui.navigate(KeyCode::Right);
        assert_eq!(ui.fan_targets(), [4000, 5000]);
        ui.navigate(KeyCode::Char('8'));
        ui.navigate(KeyCode::Left);
        assert_eq!(ui.fan_targets(), [4000, 4000]);
        for _ in 0..12 {
            ui.navigate(KeyCode::Right);
        }
        assert_eq!(ui.fan_targets(), [4000, fan::LAST]);
        for _ in 0..12 {
            ui.navigate(KeyCode::Left);
        }
        assert_eq!(ui.fan_targets(), [4000, fan::STEP]);
        ui.navigate(KeyCode::Down);
        assert_eq!(ui.selected, 0);
        ui.device_page = true;
        ui.navigate(KeyCode::Char('7'));
        assert_eq!(ui.selected, 0);
        ui.navigate(KeyCode::Up);
        assert_eq!(ui.selected, 5);
    }

    #[test]
    fn tab_does_not_wait_or_repeat_reads() {
        let mut ui = Dashboard::default();
        ui.pages[0].updated = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        ui.pages[1].task = Some(thread::spawn(move || {
            rx.recv_timeout(Duration::from_secs(2)).unwrap()
        }));
        let id = ui.pages[1].task.as_ref().unwrap().thread().id();
        for _ in 0..10 {
            ui.switch_page();
            assert!(ui.device_page);
            assert!(!ui.collect_ready());
            ui.switch_page();
        }
        assert_eq!(ui.pages[1].task.as_ref().unwrap().thread().id(), id);
        assert!(ui.pages[0].task.is_none());
        let message = ui.message.clone();
        tx.send(Ok(Snapshot::Settings(
            json!({"battery-limit":{"enabled":true}}),
        )))
        .unwrap();
        ui.finish(true);
        assert_eq!(ui.message, message);
        ui.switch_page();
        assert!(ui.pages[1].task.is_none());
        assert_eq!(ui.settings["battery-limit"]["enabled"], true);
    }

    #[test]
    fn settings_outlive_fast_changing_telemetry() {
        let mut page = Page::default();
        assert!(!page.fresh(true));
        page.updated = Some(Instant::now() - Duration::from_secs(5));
        assert!(page.fresh(true));
        assert!(!page.fresh(false));
        page.failed = true;
        assert!(!page.fresh(true));
        page.failed = false;
        page.updated = Some(Instant::now() - Duration::from_secs(31));
        assert!(!page.fresh(true));
    }
}
