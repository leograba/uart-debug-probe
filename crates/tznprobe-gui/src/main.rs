#![cfg_attr(windows, windows_subsystem = "windows")]
mod terminal;
use anyhow::Result;
use eframe::egui::{self, Color32, RichText};
use std::{
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use terminal::Tab;
use tznprobe_core::{self as core, Line, Options, Profile, Setup, Via};

fn main() -> eframe::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(tznprobe_virtual::WORKER.as_ref()) {
        tznprobe_virtual::worker();
        return Ok(());
    }
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1110., 685.])
            .with_min_inner_size([760., 490.]),
        ..Default::default()
    };
    eframe::run_native(
        "tznprobe",
        native,
        Box::new(|cc| Ok(Box::new(App::new(cc.egui_ctx.clone())))),
    )
}

struct Tunnel {
    label: String,
    stop: Arc<AtomicBool>,
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
enum Update {
    Devices(Vec<Profile>, Vec<[Option<String>; 2]>),
    Notice(String),
}
struct App {
    profiles: Vec<Profile>,
    sessions: Vec<[Option<String>; 2]>,
    chosen: String,
    uart: u8,
    via: Via,
    baud: String,
    format: String,
    monitor: bool,
    alias: String,
    ssid: String,
    pass: String,
    host: String,
    pair: String,
    local: u16,
    tabs: Vec<Tab>,
    current: usize,
    split: bool,
    eol: &'static str,
    tx: mpsc::Sender<Update>,
    rx: mpsc::Receiver<Update>,
    notice: String,
    tunnels: Vec<Tunnel>,
    confirm: bool,
    smoke: u8,
}
impl App {
    fn new(ctx: egui::Context) -> Self {
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8., 7.);
            style.spacing.button_padding = egui::vec2(9., 5.);
            style.spacing.interact_size.y = 25.;
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
            style
                .text_styles
                .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
            style.visuals.selection.bg_fill = Color32::from_rgb(1, 98, 172);
            style.visuals.selection.stroke.color = Color32::WHITE;
            if style.visuals.dark_mode {
                style.visuals.panel_fill = Color32::from_rgb(26, 32, 41);
                style.visuals.override_text_color = Some(Color32::from_rgb(219, 229, 239));
            }
        });
        let (tx, rx) = mpsc::channel();
        let send = tx.clone();
        thread::spawn(move || {
            loop {
                let _ = tznprobe_virtual::cleanup();
                let event = match core::list() {
                    Ok(p) => {
                        let sessions = p
                            .iter()
                            .map(|p| [0, 1].map(|i| core::status(&p.serial, i)))
                            .collect();
                        Update::Devices(p, sessions)
                    }
                    Err(e) => Update::Notice(format!("{e:#}")),
                };
                if send.send(event).is_err() {
                    break;
                }
                ctx.request_repaint();
                thread::sleep(Duration::from_secs(3));
            }
        });
        Self {
            profiles: vec![],
            sessions: vec![],
            chosen: String::new(),
            uart: 0,
            via: Via::Auto,
            baud: "115200".into(),
            format: "8N1".into(),
            monitor: false,
            alias: String::new(),
            ssid: String::new(),
            pass: String::new(),
            host: String::new(),
            pair: String::new(),
            local: 0,
            tabs: vec![],
            current: 0,
            split: false,
            eol: "\r",
            tx,
            rx,
            notice: "Ready".into(),
            tunnels: vec![],
            confirm: false,
            smoke: if std::env::args().any(|a| a == "--smoke-test") {
                5
            } else {
                0
            },
        }
    }
    fn selected(&self) -> Result<Profile> {
        let mut p = self
            .profiles
            .iter()
            .find(|p| p.alias == self.chosen)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("select a connected probe or saved profile"))?;
        if !self.host.is_empty() {
            p.host = Some(self.host.clone());
        }
        Ok(p)
    }
    fn options(&self) -> Result<Options> {
        Ok(Options {
            profile: self.selected()?,
            via: self.via,
            uart: self.uart,
            line: Line::parse(self.baud.parse()?, &self.format)?,
            monitor: self.monitor,
            keys: None,
        })
    }
    fn task(&mut self, f: impl FnOnce() -> Result<String> + Send + 'static) {
        self.notice = "Working…".into();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(Update::Notice(f().unwrap_or_else(|e| format!("{e:#}"))));
        });
    }
    fn open(&mut self, console: bool) {
        match self.options() {
            Ok(o) => {
                self.current = self.tabs.len();
                self.tabs.push(Tab::open(o, console))
            }
            Err(e) => self.notice = e.to_string(),
        }
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.);
        ui.horizontal(|ui| {
            logo(ui, 28.);
            ui.heading(RichText::new("tznprobe").size(25.).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(if ui.visuals().dark_mode {
                        "Light"
                    } else {
                        "Dark"
                    })
                    .clicked()
                {
                    ui.ctx().set_theme(if ui.visuals().dark_mode {
                        egui::Theme::Light
                    } else {
                        egui::Theme::Dark
                    })
                }
            });
        });
        ui.add_space(16.);
        ui.label(RichText::new("PROBES").small().strong());
        if self.profiles.is_empty() {
            ui.label("Connect a Pico W over USB or import Wi-Fi keys below.");
        }
        for (p, states) in self.profiles.iter().zip(&self.sessions) {
            ui.push_id(&p.alias, |ui| {
                let usb = if p.usb.is_some() { "USB" } else { "" };
                let wifi = if p.host.is_some() { "Wi-Fi saved" } else { "" };
                if ui
                    .selectable_label(
                        self.chosen == p.alias,
                        format!("{}   {usb}  {wifi}", p.alias),
                    )
                    .clicked()
                {
                    self.chosen = p.alias.clone();
                    self.host.clear();
                    self.confirm = false;
                }
                if self.chosen == p.alias {
                    if let Some(h) = &p.host {
                        ui.small(h);
                    }
                    for i in 0..2 {
                        let state = states[i as usize].as_deref().unwrap_or("–");
                        ui.selectable_value(&mut self.uart, i, format!("UART{i}    {state}"));
                    }
                }
            });
        }
        ui.add_space(10.);
        ui.separator();
        ui.label(RichText::new("CONNECTION").small().strong());
        ui.horizontal(|ui| {
            for (v, l) in [(Via::Auto, "Auto"), (Via::Usb, "USB"), (Via::Wifi, "Wi-Fi")] {
                ui.selectable_value(&mut self.via, v, l);
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.baud)
                    .desired_width(83.)
                    .hint_text("Baud"),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.format)
                    .desired_width(47.)
                    .hint_text("8N1"),
            );
            egui::ComboBox::from_id_salt("eol")
                .width(57.)
                .selected_text(match self.eol {
                    "\r" => "CR",
                    "\n" => "LF",
                    _ => "CRLF",
                })
                .show_ui(ui, |ui| {
                    for (v, l) in [("\r", "CR"), ("\n", "LF"), ("\r\n", "CRLF")] {
                        ui.selectable_value(&mut self.eol, v, l);
                    }
                });
        });
        ui.checkbox(&mut self.monitor, "Read-only monitor");
        ui.add_space(5.);
        if ui
            .add_sized(
                [ui.available_width(), 34.],
                egui::Button::new(
                    RichText::new("Open terminal")
                        .color(Color32::WHITE)
                        .strong(),
                )
                .fill(Color32::from_rgb(1, 105, 186)),
            )
            .clicked()
        {
            self.open(false)
        }
        if ui.button("USB management console").clicked() {
            self.open(true)
        }
        ui.add_space(8.);
        ui.collapsing("Local RFC 2217", |ui| {
            ui.label("Loopback only. Other local users can connect.");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.local).prefix("Port "));
                if ui.button("Start").clicked() {
                    match self
                        .options()
                        .and_then(|o| Ok((o, TcpListener::bind(("127.0.0.1", self.local))?)))
                    {
                        Ok((o, s)) => {
                            let stop = Arc::new(AtomicBool::new(false));
                            let url = format!("rfc2217://{}", s.local_addr().unwrap());
                            self.tunnels.push(Tunnel {
                                label: url,
                                stop: stop.clone(),
                            });
                            self.notice = "Listening on loopback".into();
                            let tx = self.tx.clone();
                            thread::spawn(move || {
                                if let Err(e) = core::serve(s, &o, &stop) {
                                    let _ = tx.send(Update::Notice(e.to_string()));
                                }
                                stop.store(true, Ordering::Relaxed);
                            });
                        }
                        Err(e) => self.notice = e.to_string(),
                    }
                }
            });
            self.tunnels.retain(|t| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(&t.label).on_hover_text("Copy endpoint").clicked() {
                        ui.ctx().copy_text(t.label.clone());
                    }
                    if ui.button("Stop").clicked() {
                        t.stop.store(true, Ordering::Relaxed)
                    }
                });
                !t.stop.load(Ordering::Relaxed)
            });
        });
        ui.collapsing("Virtual serial port", |ui| {
            ui.label("Set framing here before attaching. Attachments survive app exit.");
            if cfg!(windows) {
                ui.add(egui::TextEdit::singleline(&mut self.pair).hint_text("COM19,COM20"));
            }
            ui.horizontal(|ui| {
                if ui.button("Attach").clicked() {
                    let o = self.options();
                    let pair = self.pair.clone();
                    self.task(move || tznprobe_virtual::start(&o?, &pair))
                }
                if ui.button("Detach").clicked() {
                    let o = self.options();
                    self.task(move || {
                        o?.detach()?;
                        Ok("Detached".into())
                    });
                }
            });
        });
        ui.collapsing("Pair or import", |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.alias).hint_text("New profile name"));
            ui.add(
                egui::TextEdit::singleline(&mut self.host).hint_text("Host override (optional)"),
            );
            if ui
                .add_enabled(
                    core::valid_name(&self.alias),
                    egui::Button::new("Import key directory"),
                )
                .clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                let p = {
                    if !self.host.is_empty() {
                        Ok(Profile {
                            version: 1,
                            alias: self.alias.clone(),
                            serial: self.alias.clone(),
                            host: Some(self.host.clone()),
                            ..Default::default()
                        })
                    } else {
                        self.selected()
                    }
                };
                let alias = self.alias.clone();
                self.task(move || {
                    Ok(format!(
                        "Imported {}",
                        core::setup(p?, &alias, Setup::Import(&path))?.alias
                    ))
                });
            }
            ui.separator();
            ui.label("USB pairing · WPA2 Personal");
            ui.add(egui::TextEdit::singleline(&mut self.ssid).hint_text("2.4 GHz SSID"));
            ui.add(
                egui::TextEdit::singleline(&mut self.pass)
                    .password(true)
                    .hint_text("Passphrase"),
            );
            ui.checkbox(&mut self.confirm, "Replace all keys and reboot");
            if ui
                .add_enabled(
                    self.confirm && core::valid_name(&self.alias),
                    egui::Button::new("Pair selected probe"),
                )
                .clicked()
            {
                self.confirm = false;
                let (p, alias, ssid, pass) = (
                    self.selected(),
                    self.alias.clone(),
                    self.ssid.clone(),
                    std::mem::take(&mut self.pass),
                );
                self.task(move || {
                    Ok(format!(
                        "Paired {}",
                        core::setup(p?, &alias, Setup::Pair(&ssid, &pass))?.alias
                    ))
                });
            }
        });
        if ui.button("Diagnose").clicked() {
            let p = self.selected();
            self.task(move || Ok(core::diagnose(&p?)))
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        for event in self.rx.try_iter() {
            match event {
                Update::Devices(p, sessions) => {
                    self.sessions = sessions;
                    if self.chosen.is_empty() && p.len() == 1 {
                        self.chosen = p[0].alias.clone()
                    }
                    self.profiles = p;
                }
                Update::Notice(s) => self.notice = s,
            }
        }
        for tab in &mut self.tabs {
            tab.drain()
        }
        if self.smoke > 0 {
            self.smoke -= 1;
            if self.smoke == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close)
            }
        }
        ctx.request_repaint_after(Duration::from_millis(if self.tabs.is_empty() {
            250
        } else {
            33
        }));
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.small(format!("tznprobe {}", env!("CARGO_PKG_VERSION")));
                ui.separator();
                ui.label(&self.notice);
            });
        });
        egui::SidePanel::left("devices")
            .default_width(274.)
            .width_range(264.0..=400.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.sidebar(ui))
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.tabs.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.29);
                    logo(ui, 64.);
                    ui.add_space(12.);
                    ui.heading(RichText::new("Serial workspace").size(25.).strong());
                    if let Ok(o) = self.options() {
                        ui.label(format!(
                            "{}    ·    {:?}    ·    {} baud    ·    {}",
                            o.profile.alias,
                            o.via(),
                            self.baud,
                            self.format
                        ));
                    } else {
                        ui.label("Select a probe and UART, then open a terminal.");
                    }
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() / 2. - 115.).max(0.));
                        for i in 0..2 {
                            if ui
                                .add_sized([110., 34.], egui::Button::new(format!("Open UART{i}")))
                                .clicked()
                            {
                                self.uart = i;
                                self.open(false)
                            }
                        }
                    });
                });
                return;
            }
            let mut close = None;
            ui.horizontal_wrapped(|ui| {
                for (i, t) in self.tabs.iter().enumerate() {
                    ui.selectable_value(&mut self.current, i, &t.title);
                    if ui
                        .small_button("×")
                        .on_hover_text("Close terminal")
                        .clicked()
                    {
                        close = Some(i)
                    }
                    ui.separator();
                }
                ui.checkbox(&mut self.split, "Split");
            });
            if let Some(i) = close {
                self.tabs.remove(i);
                self.current = self.current.min(self.tabs.len().saturating_sub(1));
                return;
            }
            ui.separator();
            if self.split && self.tabs.len() > 1 {
                let second = (self.current + 1) % self.tabs.len();
                ui.columns(2, |cols| {
                    self.tabs[self.current].draw(&mut cols[0], self.eol, true);
                    self.tabs[second].draw(&mut cols[1], self.eol, false);
                })
            } else {
                self.tabs[self.current].draw(ui, self.eol, true)
            }
        });
    }
}

fn logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    let pt = |x: f32, y: f32| rect.min + size * egui::vec2(x, y);
    let paint = ui.painter();
    paint.rect_filled(rect, size * 0.24, Color32::from_rgb(26, 119, 73));
    for y in [0.34, 0.66] {
        paint.add(egui::Shape::line(
            vec![pt(0.20, y), pt(0.35, y), pt(0.65, 1. - y), pt(0.80, 1. - y)],
            egui::Stroke::new(size * 0.075, Color32::WHITE),
        ));
    }
}
