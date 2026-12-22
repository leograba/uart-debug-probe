//! All management traffic runs outside the UI thread. Keep the exact controller
//! with its review so a new alias or a USB reconnect cannot retarget a command.
use crate::theme::{self, Tone};
use anyhow::Result;
use eframe::egui;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use tznprobe_core::{
    Via,
    analysis::Target,
    control::{Action, Controller, Fixture, Outcome, Polarity, Preview, State},
};

enum Review {
    Action(Preview),
    Configure(Fixture),
    Break,
}
struct Connection {
    device: Controller,
    state: State,
    review: Option<Review>,
    at: Instant,
}
impl Connection {
    fn reload(mut self) -> Result<Self> {
        self.state = self.device.status()?;
        self.at = Instant::now();
        self.review = None;
        Ok(self)
    }

    fn apply(mut self) -> Result<Self> {
        self.state = match self.review.take().unwrap() {
            Review::Action(p) => self.device.execute(&p)?,
            Review::Configure(f) => self.device.provision(self.state.revision, f)?,
            Review::Break => self.device.break_lease(self.state.revision)?,
        };
        self.at = Instant::now();
        Ok(self)
    }
}

pub struct Panel {
    selected: String,
    via: Via,
    names: Vec<String>,
    loaded: bool,
    worker: Option<mpsc::Receiver<Result<Connection>>>,
    current: Option<Connection>,
    error: String,
    draft: Option<Fixture>,
    hold: u16,
    discharge: u16,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            selected: String::new(),
            via: Via::Auto,
            names: vec![],
            loaded: false,
            worker: None,
            current: None,
            error: String::new(),
            draft: None,
            hold: 10,
            discharge: 1000,
        }
    }
}
impl Panel {
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    fn start(&mut self, job: impl FnOnce() -> Result<Connection> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        self.current = None;
        self.draft = None;
        self.error.clear();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
    }
    fn load(&mut self) {
        self.loaded = true;
        match Target::list() {
            Ok(names) => self.names = names,
            Err(e) => self.error = e.to_string(),
        }
    }
    pub fn poll(&mut self) {
        if let Some(rx) = &self.worker {
            let answer = match rx.try_recv() {
                Ok(value) => value,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(anyhow::anyhow!(
                    "Worker stopped. Check target state before taking another action."
                )),
            };
            self.worker = None;
            match answer {
                Ok(c) => self.current = Some(c),
                Err(e) => self.error = format!("{e:#}"),
            }
        }
    }
    pub fn leave(&mut self) {
        self.current = None;
        self.loaded = false;
        self.draft = None;
    }
    pub fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut recordings = false;
        theme::page_header(
            ui,
            "Target control",
            "Inspect a fixture and review each action before changing a physical output.",
        );
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Waiting for the probe…");
            });
            return false;
        }
        if !self.loaded {
            self.load();
        }
        let prior = (self.selected.clone(), self.via);
        let mut inspect = false;
        theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("control-target")
                    .selected_text(if self.selected.is_empty() {
                        "Choose a target"
                    } else {
                        &self.selected
                    })
                    .show_ui(ui, |ui| {
                        for name in &self.names {
                            ui.selectable_value(&mut self.selected, name.clone(), name);
                        }
                    });
                for via in [Via::Auto, Via::Usb, Via::Wifi] {
                    ui.selectable_value(&mut self.via, via, theme::link(via));
                }
                if theme::secondary(ui, "Import target…", true).clicked()
                    && let Some(file) = rfd::FileDialog::new()
                        .add_filter("Target", &["toml"])
                        .pick_file()
                {
                    match Target::load(&file).and_then(|t| {
                        t.save()?;
                        Ok(t.name)
                    }) {
                        Ok(name) => {
                            self.selected = name;
                            self.current = None;
                            self.load();
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
                if theme::secondary(ui, "Refresh list", true).clicked() {
                    self.load();
                    self.current = None;
                }
                inspect = theme::secondary(ui, "Read state", self.names.contains(&self.selected))
                    .clicked();
            });
            if self.names.is_empty() {
                ui.label("Import a target description to select a probe and UART. Use schema 2 for supply and recovery.");
            }
        });
        if prior != (self.selected.clone(), self.via) {
            self.current = None;
            self.draft = None;
            self.error.clear();
        }
        if inspect {
            let name = self.selected.clone();
            let via = self.via;
            self.start(move || {
                let device = Controller::open(&name, via)?;
                let state = device.status()?;
                Ok(Connection {
                    device,
                    state,
                    review: None,
                    at: Instant::now(),
                })
            });
            return false;
        }
        if !self.error.is_empty() {
            theme::alert(ui, Tone::Danger, "Check the target", &self.error);
        }
        let Some(mut c) = self.current.take() else {
            return false;
        };
        let s = c.state;
        let t = c.device.target();
        let base = 2 + 8 * t.uart;
        theme::section(ui, "Probe output");
        theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::strong(format!(
                    "{}   ·   UART {}   ·   {}",
                    t.probe,
                    t.uart,
                    theme::link(c.device.via())
                )));
                theme::badge(
                    ui,
                    if s.leased {
                        "Worker reserved"
                    } else {
                        "Unreserved"
                    },
                    if s.leased {
                        Tone::Warning
                    } else {
                        Tone::Neutral
                    },
                );
                recordings = theme::secondary(ui, "Recordings & analysis", true).clicked();
            });
            ui.label(format!(
                "{}   ·   Fixture revision {}   ·   Read {} s ago",
                c.device.serial(),
                s.revision,
                c.at.elapsed().as_secs()
            ));
            ui.horizontal_wrapped(|ui| {
                for (name, present, active) in [
                    (
                        "Supply",
                        s.fixture.supply != Polarity::Absent,
                        s.applied.supply,
                    ),
                    (
                        "Recovery",
                        s.fixture.strap != Polarity::Absent,
                        s.applied.strap,
                    ),
                    ("Reset", s.fixture.reset, s.applied.reset),
                    ("Button", s.fixture.button, s.applied.button),
                ] {
                    let level = if !present {
                        "unconfigured"
                    } else if active {
                        "on"
                    } else {
                        "off"
                    };
                    theme::badge(
                        ui,
                        &format!("{name} · {level}"),
                        if active { Tone::Info } else { Tone::Neutral },
                    );
                }
            });
            ui.label(
                "Firmware output only. Voltage and target boot have no independent verification.",
            );
            if s.id != 0 {
                ui.label(format!("Operation {}   ·   {:?}", s.id, s.outcome));
            }
            if s.outcome == Outcome::Running {
                ui.label(format!("Next transition in about {} ms", s.remaining_ms));
            }
        });
        if let Some(review) = &c.review {
            let details=match review{
            Review::Action(p)=>p.summary(),
            Review::Configure(f)=>format!("Replace all settings on UART {}\nSupply GP{} {:?} · recovery GP{} {:?}\nReset {} · power button {} · wireless control {}",t.uart,base+2,f.supply,base+3,f.strap,f.reset,f.button,f.wireless),
            Review::Break=>"Revoke the worker lease and disable extended wireless control until the probe restarts.".into(),
        };
            theme::section(ui, "Review physical action");
            theme::alert(
                ui,
                Tone::Warning,
                "Check the fixture and attached target",
                "This may interrupt power or change boot mode. Only use protected, independently limited interfaces.",
            );
            theme::code_block(ui, "control-review", &details, 210.);
            let mut apply = false;
            ui.horizontal(|ui| {
                if theme::secondary(ui, "Back", true).clicked() {
                    c.review = None;
                }
                apply = theme::danger(
                    ui,
                    "Confirm action",
                    c.review.is_some() && c.at.elapsed() < Duration::from_secs(120),
                )
                .clicked();
            });
            if c.at.elapsed() >= Duration::from_secs(120) {
                ui.label("Review expired. Read state again.");
            }
            if apply {
                self.start(move || c.apply());
            } else {
                self.current = Some(c);
            }
            return false;
        }
        let mut requested = None;
        if !s.leased && s.revision != 0 {
            theme::section(ui, "Physical actions");
            theme::card(ui, |ui| {
                let mut choice = |ui: &mut egui::Ui, label: &str, action: Action| {
                    let reason = action.unavailable(t, s.fixture);
                    let button = theme::secondary(ui, label, reason.is_none());
                    if button.clicked() {
                        requested = Some(action);
                    }
                    if let Some(reason) = reason {
                        button.on_disabled_hover_text(reason);
                    }
                };
                ui.horizontal_wrapped(|ui| {
                    choice(ui, "Supply on", Action::On {});
                    choice(ui, "Supply off", Action::Off {});
                    choice(
                        ui,
                        "Cycle supply",
                        Action::Cycle {
                            discharge_ms: self.discharge,
                        },
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.discharge)
                            .range(100..=10000)
                            .suffix(" ms off"),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    choice(ui, "Pulse reset", Action::Reset {});
                    choice(ui, "Press power button", Action::Button {});
                    choice(ui, "Enter recovery", Action::Enter {});
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.hold)
                            .range(1..=60)
                            .suffix(" s"),
                    );
                    choice(
                        ui,
                        "Hold reset",
                        Action::Hold {
                            timeout_ms: self.hold * 1000,
                        },
                    );
                    choice(ui, "Release reset", Action::ReleaseReset {});
                    choice(
                        ui,
                        "Assert recovery",
                        Action::Assert {
                            timeout_ms: self.hold * 1000,
                        },
                    );
                    choice(ui, "Release strap", Action::Release {});
                });
                if s.outcome == Outcome::Running {
                    choice(ui, "Cancel sequence", Action::Cancel { id: s.id });
                }
            });
        }
        if c.device.via() == Via::Usb {
            if s.leased {
                if theme::danger(ui, "Review worker revocation", true).clicked() {
                    c.review = Some(Review::Break);
                }
            } else {
                ui.collapsing("Configure protected fixture over USB",|ui|{
                let f=self.draft.get_or_insert(s.fixture);
                ui.label("Select the wiring declared in your target description. Low recovery floats on release. High recovery drives both levels. Supply drives the selected level when on.");
                for (label,mode) in [(format!("Supply GP{}",base+2),&mut f.supply),(format!("Recovery GP{}",base+3),&mut f.strap)]{
                    ui.horizontal_wrapped(|ui|{
                        ui.label(label);
                        for v in [Polarity::Absent,Polarity::Low,Polarity::High]{ui.selectable_value(mode,v,format!("{v:?}"));}
                    });
                }
                theme::checkbox(ui,&mut f.reset,&format!("Reset GP{base}"));
                theme::checkbox(ui,&mut f.button,&format!("Power button GP{}",base+1));
                theme::checkbox(ui,&mut f.wireless,"Authorize the paired wireless control key for these outputs");
                ui.horizontal_wrapped(|ui|{
                    if theme::secondary(ui,"Review settings",*f!=Fixture::default()).clicked(){c.review=Some(Review::Configure(*f));}
                    if theme::danger(ui,"Review removal",s.revision!=0).clicked(){c.review=Some(Review::Configure(Fixture::default()));}
                });
            });
            }
        } else {
            ui.label("Use USB to change electrical settings or revoke a worker.");
        }
        if let Some(action) = requested {
            self.start(move || {
                let p = c.device.preview(action)?;
                c = c.reload()?;
                c.review = Some(Review::Action(p));
                Ok(c)
            });
        } else if c.review.is_none()
            && s.outcome == Outcome::Running
            && c.at.elapsed() > Duration::from_secs(1)
        {
            self.start(move || c.reload());
        } else {
            self.current = Some(c);
        }
        recordings
    }
}
