use crate::theme::{self, Tone};
use eframe::egui;
use std::{sync::mpsc, time::Duration};
use tznprobe_agents::assistant::{PROVIDERS, Prepared, Request};

/// Display name and where the request goes, for each id in `PROVIDERS`.
fn provider(id: &str) -> (&str, &'static str) {
    match id {
        "local" => ("llama.cpp server", "On this computer"),
        "ollama" => ("Ollama", "On this computer"),
        "openai" => ("OpenAI", "Online service"),
        "anthropic" => ("Anthropic", "Online service"),
        "gemini" => ("Google Gemini", "Online service"),
        "openrouter" => ("OpenRouter", "Online service"),
        "bedrock" => ("Amazon Bedrock", "Online service"),
        "acp" => ("Local agent (ACP)", "A program you choose"),
        other => (other, ""),
    }
}

#[derive(Default)]
pub struct Assistant {
    provider: usize,
    question: String,
    model: String,
    port: String,
    region: String,
    executable: String,
    args: String,
    recording: String,
    preview: Option<Prepared>,
    answer: Option<Result<String, String>>,
    error: String,
    worker: Option<mpsc::Receiver<anyhow::Result<String>>>,
}
impl Assistant {
    /// Start a question about one recording.
    pub fn record(&mut self, id: &str) {
        self.recording = id.to_string();
        self.preview = None;
        self.answer = None;
    }
    fn prepare(&self) -> anyhow::Result<Prepared> {
        let name = PROVIDERS[self.provider];
        let acp = name == "acp";
        let request =
            Request {
                provider: name.into(),
                model: if acp {
                    String::new()
                } else {
                    self.model.clone()
                },
                region: self.region.clone(),
                port: if matches!(name, "local" | "ollama") && !self.port.is_empty() {
                    Some(self.port.trim().parse().map_err(|_| {
                        anyhow::anyhow!("the port must be a number from 1 to 65535")
                    })?)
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
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200))
                }
                result => {
                    self.worker = None;
                    self.answer = Some(match result {
                        Ok(Ok(text)) => Ok(text),
                        Ok(Err(e)) => Err(format!("{e:#}")),
                        Err(_) => Err("The request stopped before an answer arrived.".into()),
                    });
                }
            }
        }
    }
    fn field(ui: &mut egui::Ui, label: &str, text: &mut String, hint: &str, width: f32) {
        theme::field_label(ui, label);
        theme::input(
            ui,
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(width),
        );
    }
    fn editor(&mut self, ui: &mut egui::Ui) {
        let id = PROVIDERS[self.provider];
        let (name, place) = provider(id);
        theme::field_label(ui, "Model provider");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("provider")
                .width(220.)
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (i, id) in PROVIDERS.iter().enumerate() {
                        ui.selectable_value(&mut self.provider, i, provider(id).0);
                    }
                });
            theme::badge(
                ui,
                place,
                if place == "On this computer" {
                    Tone::Success
                } else {
                    Tone::Warning
                },
            );
        });
        if id == "acp" {
            ui.label(
                "The program runs under your account with its own model and tools. Choose one you trust.",
            );
            theme::field_label(ui, "Agent program");
            ui.horizontal(|ui| {
                theme::input(
                    ui,
                    egui::TextEdit::singleline(&mut self.executable)
                        .hint_text("Path to the executable")
                        .desired_width(360.),
                );
                if ui.button("Browse…").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_file()
                {
                    self.executable = path.display().to_string();
                }
            });
            theme::field_label(ui, "Arguments (optional)");
            ui.label(
                egui::RichText::new("One per line. Don't put keys here.")
                    .size(12.)
                    .color(theme::of(ui).text_secondary),
            );
            theme::textarea(
                ui,
                egui::TextEdit::multiline(&mut self.args).desired_rows(2),
            );
        } else {
            Self::field(
                ui,
                "Model",
                &mut self.model,
                "Name as the provider lists it",
                360.,
            );
            if matches!(id, "local" | "ollama") {
                let default = if id == "ollama" { "11434" } else { "8080" };
                Self::field(
                    ui,
                    "Port on this computer (optional)",
                    &mut self.port,
                    default,
                    120.,
                );
            } else {
                ui.label(
                    egui::RichText::new(
                        "Uses the provider key from the environment the app was started in. The provider may charge for use.",
                    )
                    .size(12.)
                    .color(theme::of(ui).text_secondary),
                );
                if id == "bedrock" {
                    Self::field(ui, "AWS region", &mut self.region, "us-east-1", 200.);
                }
            }
        }
        Self::field(
            ui,
            "Recording (optional)",
            &mut self.recording,
            "Recording ID. Use Ask about this recording in Recordings.",
            480.,
        );
        theme::field_label(ui, "Question");
        theme::textarea(
            ui,
            egui::TextEdit::multiline(&mut self.question)
                .desired_rows(3)
                .hint_text("Why does the target stop before the login prompt?"),
        );
        if !self.error.is_empty() {
            theme::alert(ui, Tone::Danger, "The request isn't ready", &self.error);
        }
        if theme::primary(ui, "Review request", None).clicked() {
            self.error.clear();
            if self.question.trim().is_empty() {
                self.error = "Write a question first.".into();
            } else {
                match self.prepare() {
                    Ok(p) => {
                        self.answer = None;
                        self.preview = Some(p);
                    }
                    Err(e) => self.error = format!("{e:#}"),
                }
            }
        }
    }
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            "Ask",
            "Ask a model you choose about a recording. Nothing is sent until you have reviewed it.",
        );
        if self.worker.is_some() {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::strong("Waiting for the answer…"));
                });
                ui.label("A local agent may ask for permission. Check Coding agents.");
            });
            return;
        }
        if let Some(p) = &self.preview {
            theme::section(ui, "Review before sending");
            let mut back = false;
            let mut send = false;
            let place = provider(PROVIDERS[self.provider]).1;
            theme::card(ui, |ui| {
                ui.label(theme::strong(format!("To {} · {}", p.destination, p.model)).size(16.));
                let (tone, title, message) = match place {
                    "On this computer" => (
                        Tone::Info,
                        "Check this text for secrets",
                        "Everything below goes to the model server at the address above, on this computer.",
                    ),
                    "Online service" => (
                        Tone::Warning,
                        "Check this text for secrets",
                        "Everything below goes to an online service when you send. The service may keep it.",
                    ),
                    _ => (
                        Tone::Warning,
                        "Check this text for secrets",
                        "Everything below goes to the program you chose. It may send it on to its own model.",
                    ),
                };
                theme::alert(ui, tone, title, message);
                ui.label(&p.access);
                if !p.agent_args.is_empty() {
                    theme::code_block(ui, "args", &p.agent_args.join("\n"), 60.);
                }
                theme::section(ui, "Instructions");
                ui.label(p.instructions);
                theme::section(
                    ui,
                    &format!(
                        "Question and evidence · {} bytes of recording{}",
                        p.evidence_bytes,
                        if p.clipped {
                            " · clipped to the limit"
                        } else {
                            ""
                        }
                    ),
                );
                theme::code_block(ui, "prompt", &p.prompt, 260.);
                ui.horizontal(|ui| {
                    back = theme::secondary(ui, "Back to editing", true).clicked();
                    send = theme::primary(ui, "Send request", None).clicked();
                });
            });
            if back {
                self.preview = None;
            } else if send {
                let ready = self.preview.take().unwrap();
                let (tx, rx) = mpsc::channel();
                self.worker = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(ready.run());
                });
            }
            return;
        }
        match &self.answer {
            Some(Ok(text)) => {
                theme::section(ui, "Answer");
                let mut clear = false;
                theme::card(ui, |ui| {
                    ui.label(
                        egui::RichText::new(
                            "A model can be wrong. Check it against the recording before you act.",
                        )
                        .size(12.)
                        .color(theme::of(ui).text_secondary),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("reply")
                        .max_height(280.)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(text).selectable(true));
                        });
                    ui.horizontal(|ui| {
                        if ui.button("Copy answer").clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                        clear = ui.button("Clear answer").clicked();
                    });
                });
                if clear {
                    self.answer = None;
                }
                ui.add_space(8.);
            }
            Some(Err(e)) => {
                theme::alert(
                    ui,
                    Tone::Danger,
                    "No answer arrived",
                    &format!("{e}. Check the provider, model and key, then send again."),
                );
                ui.add_space(8.);
            }
            None => {}
        }
        theme::section(ui, "Request");
        theme::card(ui, |ui| self.editor(ui));
        ui.add_space(14.);
    }
}

#[test]
fn every_provider_has_a_display_name() {
    for id in PROVIDERS {
        let (name, place) = provider(id);
        assert_ne!(name, id);
        assert!(!place.is_empty());
    }
}
