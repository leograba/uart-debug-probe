use crate::theme::{self, Tone};
use eframe::egui;
use std::{sync::mpsc, time::Duration};
use tznprobe_core::{
    analysis::{self, Report, Target},
    history::History,
};

#[derive(Default)]
pub struct View {
    initialized: bool,
    names: Vec<String>,
    selected: String,
    error: String,
    watching: bool,
    report: Option<Report>,
    reference: Option<Report>,
    rx: Option<mpsc::Receiver<anyhow::Result<Report>>>,
}
impl View {
    fn refresh(&mut self) {
        match Target::list() {
            Ok(names) => {
                self.names = names;
                self.error.clear();
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    fn start(&mut self, id: String, watch: bool) {
        let name = self.selected.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.report = None;
        self.error.clear();
        self.watching = watch;
        std::thread::spawn(move || {
            let _ = tx.send((|| {
                let h = History::open()?;
                let target = Target::named(&name)?;
                let after = if watch { h.latest_sequence(&id)? } else { 0 };
                analysis::analyze(
                    &h,
                    &target,
                    &id,
                    after,
                    Duration::from_secs(if watch { 15 } else { 0 }),
                )
            })());
        });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, id: &str) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Ok(r)) => {
                    self.rx = None;
                    self.report = Some(r);
                }
                Ok(Err(e)) => {
                    self.error = format!("{e:#}");
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = "The analysis stopped before it finished.".into();
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if !self.initialized {
            self.refresh();
            self.initialized = true;
        }
        theme::section(ui, "Boot analysis");
        ui.horizontal_wrapped(|ui| {
            theme::field_label(ui, "Target");
            egui::ComboBox::from_id_salt("target")
                .width(180.)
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
            if ui.button("Import target…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Target", &["toml"])
                    .pick_file()
            {
                match Target::load(&path).and_then(|t| {
                    t.save()?;
                    Ok(t.name)
                }) {
                    Ok(name) => {
                        self.selected = name;
                        self.error.clear();
                        self.refresh();
                    }
                    Err(e) => self.error = format!("{e:#}"),
                }
            }
            if ui
                .button("Reload")
                .on_hover_text("Read the installed targets again")
                .clicked()
            {
                self.refresh();
            }
            let ready = self.rx.is_none() && !self.selected.is_empty();
            if theme::secondary(ui, "Analyze", ready).clicked() {
                self.start(id.into(), false);
            }
            if theme::secondary(ui, "Watch for 15 s", ready)
                .on_hover_text("Wait for new output, then analyze it")
                .clicked()
            {
                self.start(id.into(), true);
            }
        });
        if self.names.is_empty() && self.error.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No targets yet. A target describes the text that marks boot stages, ready and faults. Import one to analyze this recording.",
                )
                .color(theme::of(ui).text_secondary),
            );
        }
        if self.rx.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if self.watching {
                    "Watching for new output for 15 seconds…"
                } else {
                    "Analyzing…"
                });
            });
        }
        if !self.error.is_empty() {
            theme::alert(
                ui,
                Tone::Danger,
                "Boot analysis ran into a problem",
                &self.error,
            );
        }
        let Some(r) = &self.report else { return };
        if r.recording != id || r.target != self.selected {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::strong(format!(
                "{} · {}",
                count(r.boots.len(), "boot"),
                count(r.events.len(), "event")
            )));
            if r.incomplete {
                theme::badge(ui, "Partial", Tone::Warning);
            }
            match r.boots.last() {
                Some(b) if b.interrupted => theme::badge(ui, "Interrupted", Tone::Warning),
                Some(b) => match b.elapsed_ms {
                    Some(ms) => theme::badge(ui, &format!("Ready in {ms} ms"), Tone::Success),
                    None => theme::badge(ui, "Not ready", Tone::Neutral),
                },
                None => {}
            }
            let faults: usize = r.boots.iter().map(|b| b.faults).sum();
            if faults > 0 {
                theme::badge(ui, &count(faults, "fault"), Tone::Danger);
            }
        });
        if let Some(b) = &self.reference {
            ui.label(format!(
                "Reference: {} on recording {}",
                b.target, b.recording
            ));
            if b.recording == r.recording {
                ui.label("Select another recording and analyze it to compare.");
            } else if b.target == r.target {
                let d = analysis::compare(b, r);
                ui.label(match d.ready_delta_ms {
                    Some(0) => "Ready in the same time as the reference.".to_string(),
                    Some(ms) if ms > 0 => format!("Ready {ms} ms later than the reference."),
                    Some(ms) => format!("Ready {} ms sooner than the reference.", -ms),
                    None => "Ready time can't be compared: one boot didn't reach ready.".into(),
                });
                ui.label(if d.new_faults.is_empty() {
                    "No new faults.".to_string()
                } else {
                    format!("New faults: {}", d.new_faults.join(", "))
                });
                ui.label(if d.missing_stages.is_empty() {
                    "No missing stages.".to_string()
                } else {
                    format!("Missing stages: {}", d.missing_stages.join(", "))
                });
                if d.incomplete {
                    ui.label("One of the two analyses is partial, so this comparison is too.");
                }
            } else {
                match analysis::correlate(r, b, 250) {
                    Ok(pairs) => ui.label(format!(
                        "{} within 250 ms of each other on the two targets.",
                        count(pairs.nearby.len(), "event pair")
                    )),
                    Err(e) => ui.label(format!("These can't be correlated: {e}")),
                };
            }
        }
        if ui
            .button("Use as reference")
            .on_hover_text("Compare the next analysis with this one")
            .clicked()
        {
            self.reference = self.report.take();
            return;
        }
        if r.events.is_empty() {
            ui.label("No marker of this target appears in the recording.");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("events")
            .max_height(150.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("event-table")
                    .num_columns(4)
                    .striped(true)
                    .spacing([20., 4.])
                    .show(ui, |ui| {
                        for title in ["Boot", "Kind", "Marker", "Blocks"] {
                            theme::section(ui, title);
                        }
                        ui.end_row();
                        for event in &r.events {
                            ui.label(event.boot.to_string());
                            ui.label(event.kind);
                            ui.monospace(&event.marker);
                            ui.label(if event.first == event.last {
                                format!("{}", event.first)
                            } else {
                                format!("{}–{}", event.first, event.last)
                            });
                            ui.end_row();
                        }
                    });
            });
    }
}

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}
