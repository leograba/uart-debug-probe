use crate::theme::{self, Tone};
use eframe::egui;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tznprobe_core::{
    Via,
    workflow::{EXAMPLE, Plan, Report, Run},
};

type Reviewed = (Run, Via, bool);

#[derive(Default)]
pub struct Panel {
    source: String,
    /// The reviewed run with the link and privacy it was prepared for.
    prepared: Option<Reviewed>,
    reviewing: Option<mpsc::Receiver<anyhow::Result<Reviewed>>>,
    error: String,
    /// The last run ended without a report.
    stopped: bool,
    report: Option<Report>,
    stop: Arc<AtomicBool>,
    worker: Option<mpsc::Receiver<Report>>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Panel {
    pub fn running(&self) -> bool {
        self.worker.is_some() || self.reviewing.is_some()
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.reviewing {
            match rx.try_recv() {
                Ok(Ok(review)) => self.prepared = Some(review),
                Ok(Err(err)) => self.error = format!("{err:#}"),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(_) => self.error = "Unable to prepare the review.".into(),
            }
            self.reviewing = None;
        }
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(r) => {
                    self.report = Some(r);
                    self.worker = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
                Err(_) => {
                    self.worker = None;
                    self.stopped = true;
                }
            }
        }
    }
    pub fn ui(&mut self, ui: &mut egui::Ui, via: Via, private: bool) {
        theme::page_header(
            ui,
            "Workflows",
            "Run a short, fixed list of steps on a target: send, wait for text, wait for ready, or one physical action.",
        );
        if self.reviewing.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking the target for review…");
                if theme::secondary(ui, "Back to editing", true).clicked() {
                    self.reviewing = None;
                }
            });
            return;
        }
        if self.worker.is_some() {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::strong("Running the workflow…"));
                });
                ui.label("Steps already sent to the target can't be taken back.");
                if theme::secondary(ui, "Cancel remaining steps", true).clicked() {
                    self.stop.store(true, Ordering::Relaxed);
                }
            });
            return;
        }
        if self
            .prepared
            .as_ref()
            .is_some_and(|(_, v, p)| *v != via || *p != private)
        {
            self.prepared = None;
            self.error =
                "The link or Private session changed after the review. Review the workflow again."
                    .into();
        }
        if let Some((run, ..)) = &self.prepared {
            let pulse = run.has_pulse() || run.has_control();
            theme::section(ui, "Review before running");
            let (mut back, mut start) = (false, false);
            theme::card(ui, |ui| {
                if pulse {
                    theme::alert(
                        ui,
                        Tone::Warning,
                        "This workflow controls physical hardware",
                        "Check the target, wiring and timing. Supply changes can interrupt running equipment.",
                    );
                } else {
                    ui.label(
                        "Check the probe, the UART and each step. The run sends exactly this.",
                    );
                }
                theme::code_block(ui, "plan", &run.summary(), 320.);
                ui.horizontal(|ui| {
                    back = theme::secondary(ui, "Back to editing", true).clicked();
                    start = theme::primary(ui, "Run workflow", None).clicked();
                });
            });
            if back {
                self.prepared = None;
            } else if start {
                let (run, ..) = self.prepared.take().unwrap();
                let (tx, rx) = mpsc::channel();
                self.worker = Some(rx);
                self.report = None;
                self.stopped = false;
                self.stop = Arc::default();
                let stop = self.stop.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(run.execute(&|| stop.load(Ordering::Relaxed)));
                });
            }
            return;
        }
        if self.stopped {
            theme::alert(
                ui,
                Tone::Danger,
                "The run stopped without a report",
                "Some steps may have been sent. Check the newest recording before running it again.",
            );
            ui.add_space(8.);
        }
        if let Some(r) = &self.report {
            result(ui, r);
            ui.add_space(8.);
        }
        theme::section(ui, "Workflow");
        theme::card(ui, |ui| {
            ui.label(
                "The target named in the workflow chooses the probe and UART. \
                 The link and Private session come from the sidebar.",
            );
            ui.horizontal(|ui| {
                if ui.button("Open file…").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Workflow", &["toml"])
                        .pick_file()
                {
                    match Plan::load(&path).and_then(|p| p.to_toml()) {
                        Ok(text) => {
                            self.source = text;
                            self.error.clear();
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
                if ui.button("Insert example").clicked() {
                    self.source = EXAMPLE.into();
                    self.error.clear();
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("workflow-source")
                .max_height(300.)
                .show(ui, |ui| {
                    theme::textarea(
                        ui,
                        egui::TextEdit::multiline(&mut self.source)
                            .code_editor()
                            .desired_rows(12)
                            .hint_text(
                                "Paste a workflow in TOML, open a file or insert the example.",
                            ),
                    );
                });
            if !self.error.is_empty() {
                theme::alert(ui, Tone::Danger, "This workflow can't run yet", &self.error);
            }
            if theme::primary(ui, "Review workflow", None).clicked() {
                self.error.clear();
                if self.source.trim().is_empty() {
                    self.error =
                        "Add a workflow first: paste one, open a file or insert the example."
                            .into();
                } else {
                    let source = self.source.clone();
                    let (tx, rx) = mpsc::channel();
                    self.reviewing = Some(rx);
                    std::thread::spawn(move || {
                        let review = Plan::parse(&source)
                            .and_then(|plan| plan.prepare(via, private))
                            .map(|run| (run, via, private));
                        let _ = tx.send(review);
                    });
                }
            }
        });
    }
}

fn result(ui: &mut egui::Ui, r: &Report) {
    theme::section(ui, "Last run");
    theme::card(ui, |ui| {
        let seconds = r.elapsed_ms as f64 / 1000.;
        let facts = format!(
            "{} step{} completed in {seconds:.1} s. {} byte{} received.",
            r.completed,
            if r.completed == 1 { "" } else { "s" },
            r.received,
            if r.received == 1 { "" } else { "s" },
        );
        match &r.error {
            None => theme::alert(ui, Tone::Success, "Workflow passed", &facts),
            Some(e) => {
                let title = match r.failed_step {
                    Some(n) => format!("Step {n} failed: {e}"),
                    None => format!("Workflow failed: {e}"),
                };
                theme::alert(ui, Tone::Danger, &title, &facts);
            }
        }
        if let Some(id) = r.operation_id {
            ui.label(format!("Physical operation {id}"));
            if let Some(s) = r.control {
                ui.label(format!("Firmware reported {:?}", s.outcome));
            }
        }
        if let Some(pulse) = r.pulse {
            ui.label(format!("Fixture pulse: {pulse}"));
        }
        match &r.recording {
            Some(id) => {
                ui.horizontal(|ui| {
                    ui.label("Recording");
                    ui.monospace(id);
                    if ui.small_button("Copy ID").clicked() {
                        ui.ctx().copy_text(id.clone());
                    }
                });
            }
            None => {
                ui.label("Nothing was recorded for this run.");
            }
        }
    });
}
