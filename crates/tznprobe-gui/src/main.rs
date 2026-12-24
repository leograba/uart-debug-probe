#![cfg_attr(windows, windows_subsystem = "windows")]
mod agents;
mod analysis;
mod assistant;
mod control;
mod firmware;
mod history;
mod terminal;
mod theme;
mod workflow;
use anyhow::Result;
use eframe::egui::{self, RichText};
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
    if core::mux_worker() {
        return Ok(());
    }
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
/// The views of the side navigation. One is current.
#[derive(Clone, Copy, PartialEq)]
enum View {
    Serial,
    Recordings,
    Workflows,
    Control,
    Agents,
    Ask,
    SerialApps,
    Wifi,
    Firmware,
}
enum Update {
    Devices(Vec<Profile>, Vec<Vec<Option<String>>>),
    Notice(String),
}
struct App {
    view: View,
    workflow: workflow::Panel,
    control: control::Panel,
    assistant: assistant::Assistant,
    agents: agents::Panel,
    history: history::Timeline,
    firmware: firmware::Panel,
    profiles: Vec<Profile>,
    sessions: Vec<Vec<Option<String>>>,
    chosen: String,
    uart: u8,
    via: Via,
    baud: String,
    format: String,
    monitor: bool,
    private: bool,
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
        theme::apply(&ctx);
        let (tx, rx) = mpsc::channel();
        let send = tx.clone();
        thread::spawn(move || {
            loop {
                let _ = tznprobe_virtual::cleanup();
                let event = match core::list() {
                    Ok(p) => {
                        let sessions = p
                            .iter()
                            .map(|p| {
                                (0..p.channels())
                                    .map(|i| core::status(&p.serial, i))
                                    .collect()
                            })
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
            view: View::Serial,
            history: if std::env::args().any(|a| a == "--smoke-test") {
                history::Timeline::offline()
            } else {
                Default::default()
            },
            agents: Default::default(),
            workflow: Default::default(),
            control: Default::default(),
            assistant: Default::default(),
            firmware: firmware::Panel::default(),
            profiles: vec![],
            sessions: vec![],
            chosen: String::new(),
            uart: 0,
            via: Via::Auto,
            baud: "115200".into(),
            format: "8N1".into(),
            monitor: false,
            private: false,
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
                10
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
            private: self.private,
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
    fn go(&mut self, view: View) {
        if self.view == View::Control && self.view != view {
            self.control.leave();
        }
        self.view = view;
        self.firmware.visible = view == View::Firmware;
        if view == View::Recordings && self.smoke == 0 {
            self.history.open();
        }
    }
    /// Ways to hand a UART to another program.
    fn sharing(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            "Serial apps",
            "Hand a UART to a script or to another serial program. The probe, UART and line come from the sidebar.",
        );
        theme::section(ui, "Scripted session");
        theme::card(ui, |ui| {
            ui.label("Keep the UART open after closing the app. Scripts can send bytes. Use a read-only terminal to watch.");
            ui.horizontal(|ui| {
                if ui.button("Start session").clicked() {
                    let opts = self.options();
                    self.task(move || {
                        tznprobe_virtual::start_session(&opts?)?;
                        Ok("Session started".into())
                    });
                }
                if ui.button("Stop session").clicked() {
                    let opts = self.options();
                    self.task(move || {
                        opts?.stop_session()?;
                        Ok("Session stopped".into())
                    });
                }
            });
        });
        ui.add_space(8.);
        theme::section(ui, "Network serial port on this computer (RFC 2217)");
        theme::card(ui, |ui| {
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
        ui.add_space(8.);
        theme::section(ui, "Virtual serial port");
        theme::card(ui, |ui| {
            ui.label("Set framing here before attaching. Attachments survive app exit.");
            if cfg!(windows) {
                theme::input(
                    ui,
                    egui::TextEdit::singleline(&mut self.pair).hint_text("COM19,COM20"),
                );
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
        ui.add_space(14.);
    }
    /// Add a probe that is reached over Wi-Fi.
    fn pairing(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            "Wi-Fi",
            "Import a key folder someone gave you, or pair the selected probe with your network over USB.",
        );
        theme::section(ui, "Name for the new profile");
        theme::card(ui, |ui| {
            theme::field_label(ui, "Profile name");
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.alias)
                    .hint_text("bench")
                    .desired_width(280.),
            );
            ui.label(
                RichText::new("Letters, digits, dash and underscore. Importing and pairing both save under this name.")
                    .size(12.)
                    .color(theme::of(ui).text_secondary),
            );
        });
        ui.add_space(8.);
        theme::section(ui, "Import a key folder");
        theme::card(ui, |ui| {
            ui.label("Use the folder of key files that the person who paired the probe gave you.");
            theme::field_label(ui, "Host or address (optional)");
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.host)
                    .hint_text("probe-example.local")
                    .desired_width(280.),
            );
            if ui
                .add_enabled(
                    core::valid_name(&self.alias),
                    egui::Button::new("Choose key folder…"),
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
        });
        ui.add_space(8.);
        theme::section(ui, "Pair the selected probe over USB");
        theme::card(ui, |ui| {
            theme::alert(
                ui,
                theme::Tone::Warning,
                "Pairing replaces every key on the probe",
                "Existing Wi-Fi profiles for this probe stop working on every computer, and the probe restarts.",
            );
            theme::field_label(ui, "Network name (2.4 GHz, WPA2 Personal)");
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.ssid).desired_width(280.),
            );
            theme::field_label(ui, "Passphrase");
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.pass)
                    .password(true)
                    .desired_width(280.),
            );
            theme::checkbox(
                ui,
                &mut self.confirm,
                "Replace all keys and restart the probe",
            );
            let ready = self.confirm && core::valid_name(&self.alias);
            if theme::danger(ui, "Pair selected probe", ready).clicked() {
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
        ui.add_space(14.);
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.);
        ui.horizontal(|ui| {
            theme::logo(ui, 28.);
            ui.heading("tznprobe");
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
        // A firmware operation or a running workflow keeps its view until it ends.
        let locked = self.firmware.busy() || self.workflow.running() || self.control.busy();
        ui.add_enabled_ui(!locked, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            for (view, label, count) in [
                (View::Serial, "Serial", 0),
                (View::Recordings, "Recordings", 0),
                (View::Control, "Target control", 0),
                (View::Workflows, "Workflows", 0),
                (View::Agents, "Coding agents", self.agents.waiting()),
                (View::Ask, "Ask", 0),
                (View::SerialApps, "Serial apps", 0),
                (View::Wifi, "Wi-Fi", 0),
                (View::Firmware, "Firmware", 0),
            ] {
                if theme::nav_item(ui, self.view == view, label, count).clicked() {
                    self.go(view);
                }
            }
        });
        ui.add_space(10.);
        ui.separator();
        match self.view {
            View::Control => {
                ui.label("The target description picks the probe and the UART.");
                return;
            }
            View::Recordings => {
                ui.label("Recordings come from every probe. They stay on this computer.");
                return;
            }
            View::Agents => {
                ui.label("Requests come from agents registered on this computer, for any probe.");
                return;
            }
            View::Ask => {
                ui.label("A question uses a recording, not a live probe.");
                return;
            }
            _ => {}
        }
        theme::section(ui, "Probes");
        if locked {
            ui.disable();
        }
        if self.profiles.is_empty() {
            ui.label(if self.view == View::Firmware {
                "Connect a Pico W or ESP32-S3 N16R8 over USB and refresh devices."
            } else {
                "Connect a probe over USB, or import Wi-Fi keys in the Wi-Fi view."
            });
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
                    self.uart = 0;
                    self.host.clear();
                    self.confirm = false;
                }
                if self.chosen == p.alias && matches!(self.view, View::Serial | View::SerialApps) {
                    if let Some(h) = &p.host {
                        ui.small(h);
                    }
                    for i in 0..p.channels() {
                        let state = states[i as usize].as_deref().unwrap_or("–");
                        ui.selectable_value(&mut self.uart, i, format!("UART{i}    {state}"));
                    }
                }
            });
        }
        ui.add_space(10.);
        ui.separator();
        if self.view == View::Firmware {
            ui.label("Disconnect target wiring before updating. Firmware operations use USB.");
            return;
        }
        if self.view == View::Wifi {
            ui.label("Pairing uses the selected probe over USB. Importing keys needs no probe.");
            return;
        }
        theme::section(ui, "Connection");
        ui.horizontal(|ui| {
            for (v, l) in [(Via::Auto, "Auto"), (Via::Usb, "USB"), (Via::Wifi, "Wi-Fi")] {
                ui.selectable_value(&mut self.via, v, l);
            }
        });
        ui.horizontal(|ui| {
            theme::checkbox(ui, &mut self.private, "Private session");
            if self.private {
                theme::badge(ui, "Recording off", theme::Tone::Neutral);
            } else if self.monitor && self.view != View::Workflows {
                theme::badge(ui, "Monitor adds nothing", theme::Tone::Neutral);
            } else {
                theme::badge(ui, "Recording on", theme::Tone::Success);
            }
        });
        ui.label(
            RichText::new(if self.private {
                "What the target prints is not saved."
            } else {
                "What the target prints is saved on this computer for 7 days or 1 GiB. It can contain secrets."
            })
            .size(12.)
            .color(theme::of(ui).text_secondary),
        );
        if self.view == View::Workflows {
            return;
        }
        ui.horizontal(|ui| {
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.baud)
                    .desired_width(76.)
                    .hint_text("Baud"),
            );
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.format)
                    .desired_width(40.)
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
        theme::checkbox(ui, &mut self.monitor, "Read-only monitor");
        ui.add_space(4.);
        if self.view == View::SerialApps {
            return;
        }
        let width = ui.available_width();
        if theme::primary(ui, "Open terminal", Some(width)).clicked() {
            self.open(false)
        }
        if ui.button("USB management console").clicked() {
            self.open(true)
        }
        if ui.button("Diagnose").clicked() {
            let p = self.selected();
            self.task(move || Ok(core::diagnose(&p?)))
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.firmware.poll(ctx);
        self.history.poll(ctx);
        self.agents.poll();
        self.assistant.poll(ctx);
        self.workflow.poll(ctx);
        self.control.poll();
        if !self.control.busy()
            && !self.workflow.running()
            && !self.firmware.busy()
            && let Some(id) = self.history.ask.take()
        {
            self.assistant.record(&id);
            self.go(View::Ask);
        }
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
        if core::recording_failed() {
            self.notice = "RX recording stopped. Check disk space and profile permissions.".into();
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
        let t = theme::tokens(ctx.style().visuals.dark_mode);
        let chrome = egui::Frame::side_top_panel(&ctx.style()).fill(t.surface);
        egui::TopBottomPanel::bottom("status")
            .frame(chrome)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("tznprobe {}", env!("CARGO_PKG_VERSION")))
                            .small()
                            .color(t.text_secondary),
                    );
                    ui.separator();
                    ui.label(&self.notice);
                });
            });
        egui::SidePanel::left("devices")
            .frame(chrome.inner_margin(egui::Margin::same(12)))
            .default_width(theme::SIDENAV)
            .width_range(264.0..=400.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.sidebar(ui))
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            let view = match self.smoke {
                0 => self.view,
                // The smoke test draws every view once before it closes.
                n => [
                    View::Serial,
                    View::Firmware,
                    View::Wifi,
                    View::SerialApps,
                    View::Ask,
                    View::Agents,
                    View::Workflows,
                    View::Recordings,
                    View::Control,
                ][(n as usize - 1).min(8)],
            };
            let page = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                egui::ScrollArea::vertical()
                    .id_salt(view as u8)
                    .show(ui, |ui| {
                        egui::Frame::NONE
                            .inner_margin(egui::Margin::symmetric(14, 0))
                            .show(ui, |ui| {
                                ui.set_max_width(ui.available_width().min(860.));
                                add(ui)
                            });
                    });
            };
            match view {
                View::Control => {
                    return page(ui, &mut |ui| {
                        if self.control.ui(ui) {
                            self.go(View::Recordings);
                        }
                    });
                }
                View::Recordings => return page(ui, &mut |ui| self.history.ui(ui)),
                View::Agents => return page(ui, &mut |ui| self.agents.ui(ui)),
                View::Ask => return page(ui, &mut |ui| self.assistant.ui(ui)),
                View::SerialApps => return page(ui, &mut |ui| self.sharing(ui)),
                View::Wifi => return page(ui, &mut |ui| self.pairing(ui)),
                View::Workflows => {
                    let (via, private) = (self.via, self.private);
                    return page(ui, &mut |ui| self.workflow.ui(ui, via, private));
                }
                _ => {}
            }
            if view == View::Firmware {
                let device = self.selected().ok().and_then(|p| p.usb);
                let esp = device.as_ref().is_some_and(|u| u.multiplexed());
                let id = device.map(|u| u.serial).unwrap_or_default();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(14, 0))
                        .show(ui, |ui| self.firmware.show(ui, &id, esp));
                });
                return;
            }
            if self.tabs.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.29);
                    theme::logo(ui, 64.);
                    ui.add_space(12.);
                    ui.heading(theme::strong("Serial workspace").size(24.));
                    if let Ok(o) = self.options() {
                        ui.label(format!(
                            "{}    ·    {}    ·    {} baud    ·    {}",
                            o.profile.alias,
                            theme::link(o.via()),
                            self.baud,
                            self.format
                        ));
                    } else {
                        ui.label(
                            RichText::new("Select a probe and UART, then open a terminal.")
                                .color(t.text_secondary),
                        );
                    }
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        let count = self
                            .profiles
                            .iter()
                            .find(|p| p.alias == self.chosen)
                            .map_or(0, Profile::channels);
                        ui.add_space((ui.available_width() / 2. - 62. * f32::from(count)).max(0.));
                        for i in 0..count {
                            if ui
                                .add_sized(
                                    [120., theme::CONTROL_MD],
                                    egui::Button::new(format!("Open UART{i}")),
                                )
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
                theme::checkbox(ui, &mut self.split, "Split");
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
