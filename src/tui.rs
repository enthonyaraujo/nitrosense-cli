use crate::{control::{self, AppResult, Setting}, label, render, service::{self,Session}, speed, Action};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor as Fg},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use serde_json::Value;
use crate::{device, fan};
use std::io::{self, stdout, Write};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const ORANGE: Color = Color::Rgb {r:255, g:125, b:57};
const MUTED: Color = Color::Rgb {r:145, g:158, b:175};
const OPTIONS: [(Setting,&str);6] = [
    (Setting::Mode,"quiet"), (Setting::Mode,"balanced"), (Setting::Mode,"performance"),
    (Setting::Mode,"eco"), (Setting::Fan,"auto"), (Setting::Fan,"max")
];
const CUSTOM: usize = OPTIONS.len();

fn slider(target: u64) -> String {
    let pos = target / fan::STEP;
    let mut track = String::new();
    for i in 1..=fan::LAST / fan::STEP {
        track.push_str(if i < pos { "===" } else if i == pos { "=O=" } else { "---" });
    }
    format!("<{track}> {target:4} RPM")
}

struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(stdout(),ResetColor,Show,LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

enum Snapshot {
    Performance(Value, Value),
    Settings(Value),
}

fn read_page(devices: bool) -> AppResult<Snapshot> {
    if devices {
        return Ok(Snapshot::Settings(device::settings()));
    }
    let mut sdk = Session::open()?;
    let state = control::status(&mut sdk)?;
    let speeds = control::rpm(&mut sdk).unwrap_or_default();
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
        self.updated.is_some_and(|t| t.elapsed() < Duration::from_secs(ttl))
    }
}

#[derive(Default)]
struct Dashboard {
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

impl Dashboard {
    fn custom_selected(&self) -> bool {
        !self.device_page && self.selected >= CUSTOM
    }

    fn fan_targets(&self) -> [u64; 2] {
        self.targets.unwrap_or_else(|| ["cpu","gpu"].map(|key| {
            let current = self.speeds[key].as_u64()
                .filter(|v| (1..=20000).contains(v)).unwrap_or(4000);
            (current.div_ceil(fan::STEP) * fan::STEP).min(fan::LAST)
        }))
    }

    fn navigate(&mut self, code: KeyCode) {
        let count = if self.device_page { device::KEYS.len() * 2 } else { CUSTOM + 2 };
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.selected = (self.selected + count - 1) % count,
            KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1) % count,
            KeyCode::Char(c @ '1'..='8') => {
                let i = c as usize - '1' as usize;
                if i < count { self.selected = i; }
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
            _ => return,
        }
    }

    fn request(&mut self, devices: bool, force: bool) {
        let page = &mut self.pages[devices as usize];
        if page.task.is_some() || (!force && page.fresh(devices)) {
            return;
        }
        page.task = Some(thread::spawn(move || read_page(devices)));
    }

    fn show_page(&mut self, force: bool) {
        let devices = self.device_page;
        self.request(devices, force);
        let page = &self.pages[devices as usize];
        self.failed = page.task.is_none() && page.failed;
        self.message = if page.task.is_some() {
            if page.updated.is_some() { "Refreshing readings..." } else { "Reading device..." }
        } else if page.failed {
            "Some readings unavailable. Press R to retry."
        } else { "Recent readings. Press R to refresh." }.into();
    }

    fn switch_page(&mut self) {
        self.device_page = !self.device_page;
        self.selected = 0;
        self.show_page(false);
    }

    fn finish(&mut self, devices: bool) {
        let page = &mut self.pages[devices as usize];
        let Some(task) = page.task.take() else { return };
        let result = task.join().unwrap_or_else(|_| Err("Device reader stopped.".into()));
        page.updated = Some(Instant::now());
        let message = match result {
            Ok(Snapshot::Settings(rows)) => {
                self.settings = rows;
                if device::KEYS.iter().any(|k| self.settings[*k]["error"].is_string()) {
                    Err("Some settings could not be read.".into())
                } else {
                    Ok("Device settings updated.".into())
                }
            }
            Ok(Snapshot::Performance(state, speeds)) => {
                self.state = state;
                self.speeds = speeds;
                self.firmware.clear();
                Ok("Service snapshot updated.".into())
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
        if self.device_page == devices {
            self.report(message);
        }
    }

    fn collect_ready(&mut self) -> bool {
        let mut changed = false;
        for devices in [false, true] {
            if self.pages[devices as usize].task.as_ref().is_some_and(JoinHandle::is_finished) {
                self.finish(devices);
                // Warm the other tab once, after the initial SDK process has closed.
                if !devices && self.pages[1].updated.is_none() && self.pages[1].task.is_none() {
                    self.request(true, false);
                }
                changed |= self.device_page == devices;
            }
        }
        changed
    }

    fn apply(&mut self) -> AppResult<String> {
        if self.device_page {
            let key = device::KEYS[self.selected / 2];
            let op = if self.selected % 2 == 0 { "on" } else { "off" };
            let response = device::execute(key,op);
            self.settings[key] = match &response {
                Ok(row) => row.clone(),
                Err(error) => serde_json::json!({"setting":key,"error":error}),
            };
            return response.map(|v|device::describe(&v));
        }
        let mut sdk = Session::open()?;
        let (action, result) = if self.custom_selected() {
            let target = self.fan_targets();
            self.targets = Some(target);
            (Action::Custom(target), crate::persist::custom(&mut sdk,target))
        } else {
            let (kind,target) = OPTIONS[self.selected];
            (Action::Change(kind,target.into()), crate::persist::remember(&mut sdk,kind,target))
        };
        self.state = control::status(&mut sdk).unwrap_or_default();
        self.speeds = control::rpm(&mut sdk).unwrap_or_default();
        self.firmware.clear();
        Ok(render(&action, &result?))
    }

    fn report(&mut self, result: AppResult<String>) {
        self.failed = result.is_err();
        self.message = result.unwrap_or_else(|e| e);
    }

    fn draw(&self) -> io::Result<()> {
        let mut out = stdout().lock();
        let (width,height) = terminal::size()?;
        let left = width.saturating_sub(72)/2;
        let top = height.saturating_sub(21)/2;
        queue!(out,Clear(ClearType::All))?;
        let mut row = |y:u16, color:Color, line:&str| -> io::Result<()> {
            let text: String = line.chars().filter(|c| !c.is_control()).take(width.saturating_sub(left+1) as usize).collect();
            queue!(out,MoveTo(left,top+y),Fg(color),Print(text))
        };
        if width < 60 || height < 20 {
            row(0,ORANGE,"Resize to 60 x 20 or larger. Q quits.")?;
        } else if self.device_page {
            row(0, ORANGE,"N I T R O   /   S E N S E                DEVICE SETTINGS")?;
            row(1, MUTED, "----------------------------------------------------------")?;
            let titles = ["BATTERY CHARGE LIMIT", "KEYBOARD BACKLIGHT", "POWER-OFF USB CHARGING"];
            let labels = ["On    Limit to 80%", "Off   Allow full charge",
                "On    Turn off after 30 seconds", "Off   Disable the 30-second timeout",
                "On    Supply power while off", "Off   Stop power-off charging"];
            for (index,key) in device::KEYS.iter().enumerate() {
                let y = 2 + 4 * index as u16;
                let active = self.settings[*key]["enabled"].as_bool();
                let state = match active { Some(true) => "on",Some(false) => "off",None if self.pages[1].task.is_some() => "loading...", None => "unavailable" };
                row(y,MUTED,&format!("    {:<36} {}",titles[index],state))?;
                for offset in 0..2 {
                    let i = index * 2 + offset;
                    let selected = self.selected == i;
                    let current = active == Some(offset == 0);
                    let color = if selected {ORANGE} else if current {Color::Green} else {Color::White};
                    row(y + 1 + offset as u16,color,&format!(" {}  {}   {:<39} {}",
                        if selected {">"} else {" "},i+1,labels[i],if current {"*"} else {""}))?;
                }
            }
            row(14,MUTED,"----------------------------------------------------------")?;
            row(15,if self.failed {Color::Red} else {Color::Cyan}, &self.message)?;
            row(16,MUTED,"Unavailable? Check 'nitrosense settings' for details.")?;
            row(18,Color::White,"Up/Down or 1-6  Select     Enter  Apply     R  Refresh")?;
            row(19,MUTED,"Tab  Performance           Q  Quit")?;
        } else {
            let s = &self.state;
            row(0, ORANGE,"N I T R O   /   S E N S E                       ANV15-51")?;
            row(1, MUTED, "----------------------------------------------------------")?;
            row(2,Color::White,&format!("Power  {:<12} Mode  {:<14} Fan  {}",
                label(s,"power").to_uppercase(),label(s,"mode"),label(s,"fan")))?;
            row(3,Color::White,&format!("CPU    {:<12} GPU   {:<14} WMI  {}",
                speed(&self.speeds,"cpu"),speed(&self.speeds,"gpu"),
                if self.firmware.is_empty() {"--"} else {&self.firmware}))?;
            row(5,MUTED,"    PERFORMANCE MODE")?;
            row(10,MUTED,"    FAN CONTROL")?;
            for (i,(kind,name)) in OPTIONS.iter().enumerate() {
                let selected = i == self.selected;
                let active = label(s,kind.key()) == *name;
                let note = if active {"* current"} else if *name == "eco" {"battery"}
                    else if *name == "performance" || *name == "quiet" {"AC"} else {""};
                let color = if selected { ORANGE } else if active {Color::Green} else {Color::White};
                row(6+i as u16+u16::from(i>=4), color, &format!(" {}  {}   {:<18} {}",
                    if selected {">"} else {" "}, i+1,name,note))?;
            }
            let custom = self.custom_selected();
            let targets = self.fan_targets();
            for (i, name) in ["CPU", "GPU"].iter().enumerate() {
                let selected = self.selected == CUSTOM + i;
                let color = if selected { ORANGE } else if label(s,"fan") == "custom" {
                    Color::Green
                } else { Color::White };
                row(13+i as u16, color, &format!(" {}  {}   custom {}  {}",
                    if selected {">"} else {" "}, 7+i, name, slider(targets[i])))?;
            }
            row(16, if self.failed {Color::Red} else {Color::Cyan}, &self.message)?;
            row(17, MUTED, if custom { "Left/Right  +/-1000 RPM target     Enter  Apply both" }
                else { "Opening NitroSense can restore the saved scenario." })?;
            row(18, Color::White,"Up/Down or 1-8  Select     Enter  Apply     R  Refresh")?;
            row(19, MUTED,"Tab  Device settings       W  Check firmware     Q  Quit")?;
        }
        queue!(out,ResetColor)?;
        out.flush()
    }
}

pub fn run() -> io::Result<()> {
    terminal::enable_raw_mode()?;
    let _guard = Screen;
    execute!(stdout(),EnterAlternateScreen,Hide)?;
    let mut ui = Dashboard::default();
    ui.show_page(false);
    loop {
        ui.draw()?;
        // Sleep in the terminal event loop. Only use a timeout while a read is outstanding.
        while ui.pages.iter().any(|p| p.task.is_some()) {
            if ui.collect_ready() { ui.draw()?; }
            if !ui.pages.iter().any(|p| p.task.is_some()) ||
                event::poll(Duration::from_millis(32))? { break; }
        }
        let code = match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {break;}
                k.code
            }
            _ => continue,
        };
        if matches!(code, KeyCode::Esc | KeyCode::Char('q'|'Q')) {break;}
        let (width,height) = terminal::size()?;
        if (width < 60 || height < 20) && code == KeyCode::Enter {continue;}
        match code {
            KeyCode::Tab | KeyCode::BackTab => ui.switch_page(),
            KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right |
            KeyCode::Char('k'|'j'|'1'..='8') => ui.navigate(code),
            KeyCode::Char('r'|'R') => ui.show_page(true),
            KeyCode::Enter | KeyCode::Char('w'|'W') if code == KeyCode::Enter || !ui.device_page => {
                ui.failed = false;
                ui.message = if code != KeyCode::Enter { "Reading firmware..." }
                    else if ui.custom_selected() { "Tuning fans... up to 3 checks of 3 seconds each." }
                    else { "Applying and checking..." }.into();
                ui.draw()?;
                // Consume any older snapshot before applying, never after the verified write.
                ui.finish(ui.device_page);
                let result = if code == KeyCode::Enter {
                    let response = ui.apply();
                    if response.is_err() {
                        ui.pages[ui.device_page as usize].updated = None;
                    }
                    response
                } else {
                    ui.firmware.clear();
                    service::hardware().map(|v| {
                        ui.firmware = label(&v,"mode").into();
                        render(&Action::Hardware,&v)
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
    use std::sync::mpsc;

    #[test]
    fn custom_slider_has_one_thousand_rpm_steps_and_respects_page_bounds() {
        let mut ui = Dashboard::default();
        ui.speeds = json!({"cpu": 2910, "gpu": 4500});
        ui.navigate(KeyCode::Char('7'));
        assert!(ui.custom_selected());
        assert_eq!(ui.fan_targets(), [3000,5000]);
        ui.navigate(KeyCode::Right);
        assert_eq!(ui.fan_targets(), [4000,5000]);
        ui.navigate(KeyCode::Char('8'));
        ui.navigate(KeyCode::Left);
        assert_eq!(ui.fan_targets(), [4000,4000]);
        for _ in 0..12 { ui.navigate(KeyCode::Right); }
        assert_eq!(ui.fan_targets(), [4000,fan::LAST]);
        for _ in 0..12 { ui.navigate(KeyCode::Left); }
        assert_eq!(ui.fan_targets(), [4000,fan::STEP]);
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
        ui.pages[1].task = Some(thread::spawn(move || rx.recv_timeout(Duration::from_secs(2)).unwrap()));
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
        tx.send(Ok(Snapshot::Settings(json!({"battery-limit":{"enabled":true}})))).unwrap();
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
