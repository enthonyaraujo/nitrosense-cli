use crate::{control::{self, AppResult, Setting}, label, render, service::{self,Session}, speed, Action};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor as Fg},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use serde_json::Value;
use crate::device;
use std::io::{self, stdout, Write};

const ORANGE: Color = Color::Rgb {r:255, g:125, b:57};
const MUTED: Color = Color::Rgb {r:145, g:158, b:175};
const OPTIONS: [(Setting,&str);6] = [
    (Setting::Mode,"quiet"), (Setting::Mode,"balanced"), (Setting::Mode,"performance"),
    (Setting::Mode,"eco"), (Setting::Fan,"auto"), (Setting::Fan,"max")
];

struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(stdout(),ResetColor,Show,LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

#[derive(Default)]
struct Dashboard {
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
    fn refresh(&mut self) -> AppResult<()> {
        self.state = Value::Null;
        self.speeds = Value::Null;
        self.firmware.clear();
        let mut sdk = Session::open()?;
        self.state = control::status(&mut sdk)?;
        self.speeds = control::rpm(&mut sdk).unwrap_or_default();
        Ok(())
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
        let (kind,target) = OPTIONS[self.selected];
        let mut sdk = Session::open()?;
        let result = crate::persist::remember(&mut sdk,kind,target);
        self.state = control::status(&mut sdk).unwrap_or_default();
        self.speeds = control::rpm(&mut sdk).unwrap_or_default();
        self.firmware.clear();
        Ok(render(&Action::Change(kind,target.into()), &result?))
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
                let state = match active { Some(true) => "on",Some(false) => "off",None => "unavailable" };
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
            row(14, MUTED,"----------------------------------------------------------")?;
            row(15, if self.failed {Color::Red} else {Color::Cyan}, &self.message)?;
            row(16, MUTED,"Opening NitroSense can restore the saved scenario.")?;
            row(18, Color::White,"Up/Down or 1-6  Select     Enter  Apply     R  Refresh")?;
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
    let mut next = Some(KeyCode::Char('r'));
    loop {
        let code = if let Some(c) = next.take() { c } else {
            ui.draw()?;
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {break;}
                    k.code
                }
                _ => continue
            }
        };
        if matches!(code, KeyCode::Esc | KeyCode::Char('q'|'Q')) {break;}
        let (width,height) = terminal::size()?;
        if (width < 60 || height < 20) && code == KeyCode::Enter {continue;}
        match code {
            KeyCode::Tab => {
                ui.device_page = !ui.device_page;
                ui.selected = 0;
                next = Some(KeyCode::Char('r'));
            }
            KeyCode::Up | KeyCode::Char('k') => ui.selected = (ui.selected + OPTIONS.len()-1) % OPTIONS.len(),
            KeyCode::Down | KeyCode::Char('j') => ui.selected = (ui.selected+1) % OPTIONS.len(),
            KeyCode::Char(c @ '1'..='6') => ui.selected = c as usize - '1' as usize,
            KeyCode::Enter | KeyCode::Char('r'|'R'|'w'|'W') => {
                ui.failed = false;
                ui.message = if code == KeyCode::Enter {"Applying and checking..."} else {"Reading device..."}.into();
                ui.draw()?;
                let result = match code {
                    KeyCode::Enter => ui.apply(),
                    _ if ui.device_page => {
                        ui.settings = device::settings();
                        if device::KEYS.iter().any(|k| ui.settings[*k]["error"].is_string()) {
                            Err("Some settings could not be read.".into())
                        } else { Ok("Device settings updated.".into()) }
                    }
                    KeyCode::Char('w'|'W') => {
                        ui.firmware.clear();
                        service::hardware().map(|v| {
                            ui.firmware = label(&v,"mode").into();
                            render(&Action::Hardware,&v)
                        })
                    }
                    _ => ui.refresh().map(|_| "Service snapshot updated.".to_owned()),
                };
                ui.report(result);
            }
            _ => {}
        }
    }
    Ok(())
}
