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
    status: String,
    report: Option<Report>,
    reference: Option<Report>,
    rx: Option<mpsc::Receiver<anyhow::Result<Report>>>,
}
impl View {
    fn refresh(&mut self) {
        match Target::list() {
            Ok(names) => self.names = names,
            Err(e) => self.status = e.to_string(),
        }
    }
    fn start(&mut self, id: String, watch: bool) {
        let name = self.selected.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.report = None;
        self.status = if watch {
            "Watching for 15 seconds…"
        } else {
            "Scanning…"
        }
        .into();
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
                    self.status.clear();
                    self.report = Some(r);
                }
                Ok(Err(e)) => {
                    self.status = e.to_string();
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = "Analysis stopped".into();
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        ui.collapsing("Boot analysis", |ui| {
            if !self.initialized {
                self.refresh();
                self.initialized = true;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Import TOML").clicked()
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
                            self.refresh();
                            self.status.clear();
                        }
                        Err(e) => self.status = e.to_string(),
                    }
                }
                if ui.button("Refresh targets").clicked() {
                    self.refresh();
                }
                egui::ComboBox::from_id_salt("target")
                    .selected_text(&self.selected)
                    .show_ui(ui, |ui| {
                        for name in &self.names {
                            ui.selectable_value(&mut self.selected, name.clone(), name);
                        }
                    });
                ui.add_enabled_ui(self.rx.is_none() && !self.selected.is_empty(), |ui| {
                    if ui.button("Analyze").clicked() {
                        self.start(id.into(), false);
                    }
                    if ui.button("Watch").clicked() {
                        self.start(id.into(), true);
                    }
                });
            });
            ui.label(&self.status);
            if let Some(r) = &self.report
                && r.recording == id
                && r.target == self.selected
            {
                ui.label(format!(
                    "{} boots · {} events · through #{}{}",
                    r.boots.len(),
                    r.events.len(),
                    r.cursor,
                    if r.incomplete { " · partial" } else { "" }
                ));
                if let Some(b) = &self.reference {
                    ui.label(format!("Reference {} · {}", b.target, b.recording));
                    if b.recording == r.recording {
                        ui.label("Select another recording to compare.");
                    } else if b.target == r.target {
                        let d = analysis::compare(b, r);
                        ui.label(format!(
                            "Ready change {:?} ms · New faults {:?} · Missing stages {:?}",
                            d.ready_delta_ms, d.new_faults, d.missing_stages
                        ));
                    } else {
                        match analysis::correlate(r, b, 250) {
                            Ok(pairs) => ui
                                .label(format!("{} event pairs within 250 ms", pairs.nearby.len())),
                            Err(e) => ui.label(e.to_string()),
                        };
                    }
                }
                if ui.button("Use as reference").clicked() {
                    self.reference = self.report.take();
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("events")
                    .max_height(140.)
                    .show(ui, |ui| {
                        for event in &r.events {
                            ui.monospace(format!(
                                "#{}–{}  boot {}  {}  {}",
                                event.first, event.last, event.boot, event.kind, event.marker
                            ));
                        }
                    });
            }
        });
    }
}
