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
    control::{Action, Controller, Fixture, Outcome, Polarity, Preview, Rejected, State, Unknown},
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
    title: &'static str,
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
            title: "",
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
            Err(e) => {
                self.title = "The target list could not be read";
                self.error = e.to_string();
            }
        }
    }
    pub fn poll(&mut self) {
        if let Some(rx) = &self.worker {
            let answer = match rx.try_recv() {
                Ok(value) => value,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => {
                    self.worker = None;
                    self.title = UNKNOWN;
                    self.error =
                        "The app stopped waiting for the probe. Read the state before taking another action."
                            .into();
                    return;
                }
            };
            self.worker = None;
            match answer {
                Ok(c) => self.current = Some(c),
                Err(e) => {
                    self.title = error_title(&e);
                    self.error = format!("{e:#}");
                }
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
            "Switch a target's supply, reset it or hold its recovery strap through your fixture. Every action is reviewed first.",
        );
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Talking to the probe. A recipe can take a few seconds.");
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
                        Err(e) => {
                            self.title = "The target description was not imported";
                            self.error = e.to_string();
                        }
                    }
                }
                if theme::secondary(ui, "Refresh list", true).clicked() {
                    self.load();
                    self.current = None;
                }
                let ready = self.names.contains(&self.selected);
                inspect = if ready && self.current.is_none() {
                    theme::primary(ui, "Read state", None).clicked()
                } else {
                    theme::secondary(ui, "Read state", ready).clicked()
                };
            });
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
            theme::alert(ui, Tone::Danger, self.title, &self.error);
        }
        let Some(mut c) = self.current.take() else {
            if self.names.is_empty() && self.error.is_empty() {
                theme::empty_state(
                    ui,
                    "No targets yet",
                    "A target description names the probe, the UART and the wired outputs. Import one to begin.",
                );
            } else if self.error.is_empty() && !self.busy() {
                theme::empty_state(
                    ui,
                    "Nothing read yet",
                    "Choose a target and a link, then read its state. Reading changes nothing.",
                );
            }
            return false;
        };
        let s = c.state;
        let t = c.device.target();
        let [reset, button, supply, strap] = pin_names(c.device.profile(), t.uart);
        let usb = c.device.via() == Via::Usb;
        if let Some(review) = &c.review {
            let (title, action, destructive, details) = match review {
                Review::Action(p) => {
                    let (label, destructive) = verb(&p.action);
                    (label.to_string(), label, destructive, describe(p))
                }
                Review::Configure(f) if *f == Fixture::default() => (
                    "Remove fixture settings".into(),
                    "Remove fixture settings",
                    true,
                    format!(
                        "UART {} on {}\nAll four outputs are released and no longer driven.\nWi-Fi control for this channel is withdrawn.",
                        t.uart, t.probe
                    ),
                ),
                Review::Configure(f) => (
                    "Replace fixture settings".into(),
                    "Replace fixture settings",
                    true,
                    format!(
                        "UART {} on {}\nSupply, {}: {}\nRecovery strap, {}: {}\nReset, {}: {}\nPower button, {}: {}\nControl over Wi-Fi: {}\nEvery earlier setting for this channel is replaced.",
                        t.uart,
                        t.probe,
                        supply,
                        polarity(f.supply, true),
                        strap,
                        polarity(f.strap, false),
                        reset,
                        enabled(f.reset),
                        button,
                        enabled(f.button),
                        if f.wireless {
                            "allowed for holders of the control key"
                        } else {
                            "not allowed"
                        },
                    ),
                ),
                Review::Break => (
                    "Revoke the worker".into(),
                    "Revoke worker",
                    true,
                    "The worker loses its reservation of this channel.\nExtended control over Wi-Fi is denied until the probe restarts.\nRead the state afterwards before taking another action.".into(),
                ),
            };
            let expired = c.at.elapsed() >= Duration::from_secs(120);
            theme::section(ui, &format!("Review: {title}"));
            theme::alert(
                ui,
                Tone::Warning,
                "Check the fixture and the target on your bench",
                "This can cut power or change how the target starts. Only use protected, independently limited interfaces. The probe cannot see the result.",
            );
            ui.label(format!(
                "Now, as set by the probe: {}   ·   Read {} s ago",
                levels(&s),
                c.at.elapsed().as_secs()
            ));
            theme::code_block(ui, "control-review", &details, 210.);
            let (mut apply, mut again) = (false, false);
            if expired {
                theme::alert(
                    ui,
                    Tone::Warning,
                    "The state was read more than two minutes ago",
                    "Read it again, then review the action once more.",
                );
            }
            ui.horizontal(|ui| {
                if theme::secondary(ui, "Back", true).clicked() {
                    c.review = None;
                }
                if expired {
                    again = theme::primary(ui, "Read state again", None).clicked();
                } else if destructive {
                    apply = theme::danger(ui, action, true).clicked();
                } else {
                    apply = theme::primary(ui, action, None).clicked();
                }
            });
            if apply && c.review.is_some() {
                self.start(move || c.apply());
            } else if again {
                self.start(move || c.reload());
            } else {
                self.current = Some(c);
            }
            return false;
        }
        theme::section(ui, "Outputs");
        let mut requested = None;
        let mut revoke = false;
        theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::strong(format!(
                    "{}   ·   UART {}   ·   {}",
                    t.probe,
                    t.uart,
                    theme::link(c.device.via())
                )));
                if s.leased {
                    theme::badge(ui, "Reserved by a worker", Tone::Warning);
                }
            });
            ui.label(
                egui::RichText::new(format!(
                    "Probe {}   ·   Fixture revision {}   ·   Read {} s ago",
                    c.device.serial(),
                    s.revision,
                    c.at.elapsed().as_secs()
                ))
                .color(theme::of(ui).text_secondary),
            );
            ui.add_space(6.);
            theme::alert(
                ui,
                Tone::Info,
                "",
                "These are the levels the probe set. It measures nothing: check voltage and boot yourself.",
            );
            ui.add_space(6.);
            if s.revision == 0 {
                ui.label("No output is enabled for this channel yet.");
                return;
            }
            let free = !s.leased;
            let mut choice = |ui: &mut egui::Ui, label: &str, action: Action| {
                let reason = action.unavailable(t, s.fixture);
                let button = theme::secondary(ui, label, free && reason.is_none());
                if button.clicked() {
                    requested = Some(action);
                }
                if let Some(reason) = reason {
                    button.on_disabled_hover_text(reason);
                } else if !free {
                    button.on_disabled_hover_text("A worker has reserved this channel.");
                }
            };
            let level = |ui: &mut egui::Ui, present: bool, active: bool, on: &str, off: &str| {
                if !present {
                    theme::badge(ui, "Not enabled", Tone::Neutral);
                } else if active {
                    theme::badge(ui, on, Tone::Info);
                } else {
                    theme::badge(ui, off, Tone::Neutral);
                }
            };
            egui::Grid::new("control-outputs")
                .num_columns(3)
                .spacing([16., 10.])
                .show(ui, |ui| {
                    ui.label(theme::strong(format!("Supply · {supply}")));
                    level(
                        ui,
                        s.fixture.supply != Polarity::Absent,
                        s.applied.supply,
                        "On",
                        "Off",
                    );
                    ui.horizontal(|ui| {
                        choice(ui, "Switch on", Action::On {});
                        choice(ui, "Switch off", Action::Off {});
                        choice(
                            ui,
                            "Cycle",
                            Action::Cycle {
                                discharge_ms: self.discharge,
                            },
                        );
                        ui.label("off for");
                        ui.add(
                            egui::DragValue::new(&mut self.discharge)
                                .range(100..=10000)
                                .suffix(" ms"),
                        );
                    });
                    ui.end_row();
                    ui.label(theme::strong(format!("Reset · {reset}")));
                    level(ui, s.fixture.reset, s.applied.reset, "Held", "Released");
                    ui.horizontal(|ui| {
                        choice(ui, "Pulse", Action::Reset {});
                        choice(
                            ui,
                            "Hold",
                            Action::Hold {
                                timeout_ms: self.hold * 1000,
                            },
                        );
                        choice(ui, "Release", Action::ReleaseReset {});
                    });
                    ui.end_row();
                    ui.label(theme::strong(format!("Power button · {button}")));
                    level(
                        ui,
                        s.fixture.button,
                        s.applied.button,
                        "Pressed",
                        "Released",
                    );
                    ui.horizontal(|ui| choice(ui, "Press", Action::Button {}));
                    ui.end_row();
                    ui.label(theme::strong(format!("Recovery strap · {strap}")));
                    level(
                        ui,
                        s.fixture.strap != Polarity::Absent,
                        s.applied.strap,
                        "Held",
                        "Released",
                    );
                    ui.horizontal(|ui| {
                        choice(ui, "Run recipe", Action::Enter {});
                        choice(
                            ui,
                            "Hold",
                            Action::Assert {
                                timeout_ms: self.hold * 1000,
                            },
                        );
                        choice(ui, "Release", Action::Release {});
                    });
                    ui.end_row();
                });
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.label("Holds last");
                ui.add(
                    egui::DragValue::new(&mut self.hold)
                        .range(1..=60)
                        .suffix(" s"),
                );
                ui.label("unless released sooner.");
            });
            if s.id != 0 {
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Last action");
                    let (word, kind) = match s.outcome {
                        Outcome::Running => ("Running", Tone::Info),
                        Outcome::Completed => ("Completed", Tone::Success),
                        Outcome::Cancelled => ("Cancelled", Tone::Warning),
                        Outcome::None => ("None", Tone::Neutral),
                    };
                    theme::badge(ui, word, kind);
                    if s.outcome == Outcome::Running {
                        ui.label(format!("next step in about {} ms", s.remaining_ms));
                        choice(ui, "Cancel sequence", Action::Cancel { id: s.id });
                    }
                    ui.label(
                        egui::RichText::new(format!("ID {}", s.id))
                            .color(theme::of(ui).text_secondary),
                    );
                });
            }
        });
        ui.horizontal(|ui| {
            recordings = theme::secondary(ui, "Open recordings", true).clicked();
            if s.leased && usb {
                revoke = theme::danger(ui, "Revoke worker…", true).clicked();
            }
        });
        if revoke {
            c.review = Some(Review::Break);
        }
        if !usb {
            ui.label(
                egui::RichText::new(
                    "Outputs are enabled, changed and removed over USB only. Workers are revoked there too.",
                )
                .color(theme::of(ui).text_secondary),
            );
        } else if !s.leased {
            theme::section(ui, "Fixture settings · USB only");
            theme::card(ui, |ui| {
                let f = self.draft.get_or_insert(s.fixture);
                ui.label("Enable only the lines your fixture has, as declared in the target description. A low recovery strap floats when released; a high one is driven at both levels. Supply drives the selected level when on.");
                ui.add_space(4.);
                egui::Grid::new("control-fixture")
                    .num_columns(2)
                    .spacing([16., 8.])
                    .show(ui, |ui| {
                        for (label, mode, supply) in [
                            (format!("Supply · {supply}"), &mut f.supply, true),
                            (format!("Recovery strap · {strap}"), &mut f.strap, false),
                        ] {
                            ui.label(theme::strong(label));
                            ui.horizontal(|ui| {
                                for v in [Polarity::Absent, Polarity::Low, Polarity::High] {
                                    ui.selectable_value(mode, v, polarity(v, supply));
                                }
                            });
                            ui.end_row();
                        }
                    });
                theme::checkbox(ui, &mut f.reset, &format!("Reset · {reset}"));
                theme::checkbox(ui, &mut f.button, &format!("Power button · {button}"));
                theme::checkbox(
                    ui,
                    &mut f.wireless,
                    "Allow these outputs over Wi-Fi for holders of the control key",
                );
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    if theme::secondary(ui, "Review settings", *f != Fixture::default()).clicked() {
                        c.review = Some(Review::Configure(*f));
                    }
                    if theme::danger(ui, "Remove settings…", s.revision != 0).clicked() {
                        c.review = Some(Review::Configure(Fixture::default()));
                    }
                });
            });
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

/// The button that confirms an action names it. Actions that can cut power,
/// restart the target or change how it starts are marked destructive.
fn verb(action: &Action) -> (&'static str, bool) {
    use Action::*;
    match action {
        On {} => ("Switch supply on", false),
        Off {} => ("Cut supply", true),
        Cycle { .. } => ("Cycle supply", true),
        Reset {} => ("Pulse reset", true),
        Hold { .. } => ("Hold reset", true),
        ReleaseReset {} => ("Release reset", false),
        Button {} => ("Press power button", true),
        Enter {} => ("Run recovery recipe", true),
        Assert { .. } => ("Hold recovery strap", true),
        Release {} => ("Release strap", false),
        Cancel { .. } => ("Cancel sequence", false),
    }
}

fn polarity(value: Polarity, supply: bool) -> &'static str {
    match (value, supply) {
        (Polarity::Absent, _) => "Not connected",
        (Polarity::Low, true) => "On when low",
        (Polarity::High, true) => "On when high",
        (Polarity::Low, false) => "Active low",
        (Polarity::High, false) => "Active high",
    }
}

fn enabled(value: bool) -> &'static str {
    if value { "enabled" } else { "not connected" }
}

const UNKNOWN: &str = "The outcome is unknown. Do not repeat the action";

fn levels(s: &State) -> String {
    let word = |present: bool, active: bool, on: &'static str, off: &'static str| {
        if !present {
            "not enabled"
        } else if active {
            on
        } else {
            off
        }
    };
    format!(
        "supply {} · reset {} · button {} · strap {}",
        word(
            s.fixture.supply != Polarity::Absent,
            s.applied.supply,
            "on",
            "off"
        ),
        word(s.fixture.reset, s.applied.reset, "held", "released"),
        word(s.fixture.button, s.applied.button, "pressed", "released"),
        word(
            s.fixture.strap != Polarity::Absent,
            s.applied.strap,
            "held",
            "released"
        ),
    )
}

/// Says first whether anything may have changed on the bench.
fn error_title(error: &anyhow::Error) -> &'static str {
    // The text match is a fallback and errs on the side of caution.
    let text = format!("{error:#}");
    if error.is::<Unknown>()
        || error.chain().any(|e| e.is::<Unknown>())
        || text.contains("outcome unknown")
    {
        UNKNOWN
    } else if error.is::<Rejected>() || error.chain().any(|e| e.is::<Rejected>()) {
        "The probe refused. Nothing was changed"
    } else {
        "The request did not complete"
    }
}

/// The shared summary keeps its sentence about the action. The lines around
/// it are rewritten in the words this view uses.
fn describe(p: &Preview) -> String {
    let summary = p.summary();
    let lines: Vec<&str> = summary.lines().collect();
    // First line names the target, last line the wiring and request.
    let steps = match lines.len() {
        0..=2 => summary.clone(),
        n => lines[1..n - 1].join("\n"),
    };
    let pins = p
        .pins
        .iter()
        .map(|n| format!("GP{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Target {} · UART {} on {} · over {}\nPins driven: {}\n{}\nWiring: supply {} · recovery strap {}\nRequest {}",
        p.target,
        p.uart,
        p.probe,
        theme::link(p.via),
        pins,
        steps,
        polarity(p.fixture.supply, true).to_lowercase(),
        polarity(p.fixture.strap, false).to_lowercase(),
        p.id
    )
}

/// Reset, button, supply and strap pins as the selected board numbers them.
fn pin_names(profile: &tznprobe_core::Profile, uart: u8) -> [String; 4] {
    let pins = profile.pins(uart).expect("checked when the target opened");
    pins.map(|n| format!("GP{n}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_labels_follow_the_board() {
        let board = |version| tznprobe_core::Profile {
            version,
            ..Default::default()
        };
        assert_eq!(pin_names(&board(1), 1), ["GP10", "GP11", "GP12", "GP13"]);
        assert_eq!(pin_names(&board(2), 0), ["GP4", "GP5", "GP6", "GP7"]);
        assert_eq!(pin_names(&board(2), 2), ["GP12", "GP1", "GP2", "GP21"]);
    }
    #[test]
    fn confirmation_names_the_action_and_marks_interruptions() {
        assert_eq!(verb(&Action::Off {}), ("Cut supply", true));
        assert_eq!(verb(&Action::On {}), ("Switch supply on", false));
        assert_eq!(verb(&Action::Enter {}), ("Run recovery recipe", true));
        assert!(!verb(&Action::Cancel { id: 1 }).1);
    }
    #[test]
    fn errors_say_whether_the_bench_may_have_changed() {
        let unknown = anyhow::Error::new(Rejected(16)).context(Unknown(7));
        assert!(error_title(&unknown).starts_with("The outcome is unknown"));
        let rejected = anyhow::Error::new(Rejected(16)).context("fixture");
        assert!(error_title(&rejected).contains("Nothing was changed"));
        let watching = anyhow::Error::new(Unknown(7)).context("Stopped watching");
        assert!(error_title(&watching).starts_with("The outcome is unknown"));
        let buried = anyhow::anyhow!("link lost")
            .context(Unknown(7))
            .context("apply");
        assert!(error_title(&buried).starts_with("The outcome is unknown"));
        let other = anyhow::anyhow!("timed out");
        assert_eq!(error_title(&other), "The request did not complete");
    }
    #[test]
    fn polarity_uses_plain_words() {
        assert_eq!(polarity(Polarity::Absent, true), "Not connected");
        assert_eq!(polarity(Polarity::Low, false), "Active low");
    }
}
