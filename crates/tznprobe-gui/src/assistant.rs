use eframe::egui;
use std::{sync::mpsc, time::Duration};
use tznprobe_agents::assistant::{PROVIDERS, Prepared, Request};

#[derive(Default)]
pub struct Assistant {
    pub visible: bool,
    provider: usize,
    question: String,
    model: String,
    port: String,
    region: String,
    executable: String,
    args: String,
    recording: String,
    preview: Option<Prepared>,
    answer: String,
    worker: Option<mpsc::Receiver<anyhow::Result<String>>>,
}
impl Assistant {
    pub fn record(&mut self, id: &str) {
        self.recording = id.to_string();
        self.preview = None;
        self.visible = true;
    }
    fn prepare(&self) -> anyhow::Result<Prepared> {
        let name = PROVIDERS[self.provider];
        let acp = name == "acp";
        let request = Request {
            provider: name.into(),
            model: if acp {
                String::new()
            } else {
                self.model.clone()
            },
            region: self.region.clone(),
            port: if matches!(name, "local" | "ollama") && !self.port.is_empty() {
                Some(self.port.parse()?)
            } else {
                None
            },
            agent: acp.then(|| self.executable.clone().into()),
            args: if acp {
                self.args.lines().map(str::to_string).collect()
            } else {
                vec![]
            },
            question: self.question.clone(),
            recording: (!self.recording.is_empty()).then(|| self.recording.clone()),
        };
        request.prepare()
    }
    fn editor(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_label("Provider")
            .selected_text(PROVIDERS[self.provider])
            .show_ui(ui, |ui| {
                for (i, name) in PROVIDERS.iter().enumerate() {
                    ui.selectable_value(&mut self.provider, i, *name);
                }
            });
        let provider = PROVIDERS[self.provider];
        if provider == "acp" {
            ui.label("Choose a trusted local agent. It runs under your OS account and may use its own model and tools.");
            ui.horizontal(|ui| {
                if ui.button("Choose executable").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_file()
                {
                    self.executable = path.display().to_string();
                }
                ui.text_edit_singleline(&mut self.executable);
            });
            ui.label("Arguments · one per line, no keys");
            ui.text_edit_multiline(&mut self.args);
        } else {
            ui.label("Model name");
            ui.text_edit_singleline(&mut self.model);
            if matches!(provider, "local" | "ollama") {
                let default = if provider == "ollama" { 11434 } else { 8080 };
                ui.label(format!("Loopback port · default {default}"));
                ui.text_edit_singleline(&mut self.port);
            } else {
                ui.label("Uses your provider credential from the app environment. Usage may incur charges.");
                if provider == "bedrock" {
                    ui.label("AWS region");
                    ui.text_edit_singleline(&mut self.region);
                }
            }
        }
        ui.label("Recording ID · optional");
        ui.text_edit_singleline(&mut self.recording);
        ui.label("Question");
        ui.text_edit_multiline(&mut self.question);
        if ui.button("Preview request").clicked() {
            self.answer.clear();
            match self.prepare() {
                Ok(p) => self.preview = Some(p),
                Err(e) => self.answer = e.to_string(),
            }
        }
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200))
                }
                result => {
                    self.worker = None;
                    self.answer = match result {
                        Ok(Ok(text)) => text,
                        Ok(Err(e)) => e.to_string(),
                        Err(_) => "Assistant stopped".into(),
                    }
                }
            }
        }
        let mut visible = self.visible;
        egui::Window::new("Ask about a target")
            .open(&mut visible)
            .default_width(580.)
            .show(ctx, |ui| {
                if self.worker.is_some() {
                    ui.spinner();
                    ui.label(
                        "Waiting for the assistant. Check Coding agents for permission requests.",
                    );
                } else if let Some(p) = &self.preview {
                    ui.strong(format!("{} · {}", p.destination, p.model));
                    ui.label("Review this request for secrets. The service may retain it.");
                    egui::ScrollArea::vertical()
                        .max_height(270.)
                        .show(ui, |ui| {
                            ui.label(&p.access);
                            for arg in &p.agent_args {
                                ui.monospace(format!("{arg:?}"));
                            }
                            ui.label(p.instructions);
                            ui.monospace(&p.prompt);
                        });
                    ui.horizontal(|ui| {
                        if ui.button("Edit").clicked() {
                            self.preview = None;
                        } else if ui.button("Send once").clicked() {
                            let ready = self.preview.take().unwrap();
                            let (tx, rx) = mpsc::channel();
                            self.worker = Some(rx);
                            std::thread::spawn(move || {
                                let _ = tx.send(ready.run());
                            });
                        }
                    });
                } else {
                    self.editor(ui);
                }
                if !self.answer.is_empty() {
                    ui.separator();
                    ui.label("Review suggestions before acting on them.");
                    egui::ScrollArea::vertical()
                        .id_salt("reply")
                        .max_height(200.)
                        .show(ui, |ui| {
                            ui.label(&self.answer);
                        });
                    if ui.button("Clear").clicked() {
                        self.answer.clear();
                        self.question.clear();
                        self.recording.clear();
                    }
                }
            });
        self.visible = visible;
    }
}
