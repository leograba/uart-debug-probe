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

#[derive(Default)]
pub struct Panel {
    source: String,
    /// The reviewed run with the link and privacy it was prepared for.
    prepared: Option<(Run, Via, bool)>,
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

/// The review text as indented lines. It is the same data the run is bound to.
fn readable(preview: &str) -> String {
    preview
        .starts_with('{')
        .then(|| serde_pretty(preview))
        .flatten()
        .unwrap_or_else(|| preview.to_string())
}
/// Indents compact JSON without parsing values, so nothing is reinterpreted.
fn serde_pretty(text: &str) -> Option<String> {
    let mut out = String::new();
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    let pad = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    for c in text.chars() {
        if quoted {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                out.push(c);
            }
            '{' | '[' => {
                depth += 1;
                out.push(c);
                pad(&mut out, depth);
            }
            '}' | ']' => {
                depth = depth.checked_sub(1)?;
                pad(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                pad(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    (depth == 0 && !quoted).then_some(out)
}

impl Panel {
    pub fn running(&self) -> bool {
        self.worker.is_some()
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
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
            "Run a short, fixed list of steps on a target: send, wait for text, wait for ready, or one pulse.",
        );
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
            let pulse = run.has_pulse();
            theme::section(ui, "Review before running");
            let (mut back, mut start) = (false, false);
            theme::card(ui, |ui| {
                if pulse {
                    theme::alert(
                        ui,
                        Tone::Warning,
                        "This workflow pulses a fixture pin",
                        "A reset or power-button pulse interrupts the target. Check the probe, the pin and the wiring below.",
                    );
                } else {
                    ui.label(
                        "Check the probe, the UART and each step. The run sends exactly this.",
                    );
                }
                theme::code_block(ui, "plan", &readable(&run.preview()), 320.);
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
                    match Plan::parse(&self.source).and_then(|p| p.prepare(via, private)) {
                        Ok(run) => self.prepared = Some((run, via, private)),
                        Err(e) => self.error = format!("{e:#}"),
                    }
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

#[test]
fn review_text_keeps_every_character_of_the_plan() {
    let compact = r#"{"gpio":null,"plan":{"steps":[{"send":"a,b: {\"x\"}\r\n"}]},"uart":0}"#;
    let shown = readable(compact);
    assert!(shown.lines().count() > 5);
    let strip = |s: &str| {
        let (mut out, mut quoted, mut escaped) = (String::new(), false, false);
        for c in s.chars() {
            if quoted {
                out.push(c);
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '"' => quoted = false,
                    _ => {}
                }
            } else if !c.is_whitespace() {
                quoted = c == '"';
                out.push(c);
            }
        }
        out
    };
    assert_eq!(strip(&shown), compact);
    assert_eq!(readable("not json }"), "not json }");
}
