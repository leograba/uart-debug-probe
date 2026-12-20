use eframe::egui;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use tznprobe_agents::{
    policy::{Broker, Request},
    setup,
};

#[derive(Default)]
pub struct Panel {
    pub visible: bool,
    index: usize,
    remove: bool,
    registration: Option<mpsc::Receiver<anyhow::Result<()>>>,
    items: Vec<Request>,
    audit: bool,
    updated: Option<Instant>,
    message: String,
    pending: Option<mpsc::Receiver<anyhow::Result<Vec<Request>>>>,
}

impl Panel {
    pub fn button(&self) -> String {
        let n = self.items.iter().filter(|r| r.decision == "ask").count();
        if n > 0 {
            format!("Coding agents · {n} pending")
        } else {
            "Coding agents".into()
        }
    }
    fn task(&mut self, action: impl FnOnce(&mut Broker) -> anyhow::Result<()> + Send + 'static) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let audit = self.audit;
        std::thread::spawn(move || {
            let _ = tx.send((|| {
                let mut b = Broker::open()?;
                action(&mut b)?;
                b.list(audit)
            })());
        });
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    self.updated = Some(Instant::now());
                    match result {
                        Ok(items) => self.items = items,
                        Err(e) => self.message = e.to_string(),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.message = "Agent task stopped".into();
                }
                _ => {}
            }
        }
        if let Some(rx) = &self.registration {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    self.registration = None;
                    self.message = match result {
                        Ok(Ok(())) => "Configuration updated. Restart the agent.".into(),
                        Ok(Err(e)) => e.to_string(),
                        Err(_) => "Registration worker stopped".into(),
                    }
                }
            }
        }
        if self
            .updated
            .is_none_or(|at| at.elapsed() > Duration::from_secs(1))
        {
            self.task(|_| Ok(()));
        }
        if !self.visible {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let mut open = self.visible;
        egui::Window::new("Coding agents")
            .open(&mut open)
            .default_width(570.)
            .show(ctx, |ui| {
                self.setup(ui);
                ui.label(&self.message);
                ui.heading("Permissions");
                ui.label("Allow lasts up to an hour for this connection, action and source.");
                ui.label("Repeated writes require identical bytes. Output may contain secrets.");
                if ui
                    .checkbox(&mut self.audit, "Include recent decisions")
                    .changed()
                {
                    self.updated = None;
                }
                self.requests(ui);
            });
        self.visible = open;
    }

    fn setup(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Connect an agent", |ui| {
            egui::ComboBox::from_id_salt("agent-client")
                .selected_text(setup::CLIENTS[self.index])
                .show_ui(ui, |ui| {
                    for (i, name) in setup::CLIENTS.iter().enumerate() {
                        ui.selectable_value(&mut self.index, i, *name);
                    }
                });
            let client = setup::CLIENTS[self.index];
            ui.checkbox(&mut self.remove, "Remove registration");
            let remove = self.remove;
            if let Ok(preview) = setup::configure(client, false, remove) {
                ui.label(format!(
                    "Client {}",
                    preview["resolved"].as_str().unwrap_or("missing from PATH")
                ));
                ui.monospace(preview["server"].to_string());
                ui.label(preview["notice"].as_str().unwrap_or_default());
                if ui
                    .add_enabled(
                        self.registration.is_none(),
                        egui::Button::new(if remove {
                            "Remove MCP server"
                        } else {
                            "Register MCP server"
                        }),
                    )
                    .clicked()
                {
                    self.message = "Updating configuration…".into();
                    let (tx, rx) = mpsc::channel();
                    self.registration = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(setup::configure(client, true, remove).map(drop));
                    });
                }
                if ui.button("Copy portable skill").clicked() {
                    ui.ctx().copy_text(tznprobe_agents::SKILL.into());
                }
            }
        });
    }
    fn requests(&mut self, ui: &mut egui::Ui) {
        let mut decision = None;
        egui::ScrollArea::vertical()
            .max_height(360.)
            .show(ui, |ui| {
                if self.items.is_empty() {
                    ui.label("No requests");
                }
                for r in &self.items {
                    ui.separator();
                    ui.strong(format!("{} · {}", r.action, r.scope));
                    ui.monospace(format!("Agent {} · {}", r.client, r.decision));
                    if !r.preview.is_empty() {
                        ui.monospace(&r.preview);
                    }
                    ui.add_enabled_ui(self.pending.is_none(), |ui| {
                        ui.horizontal(|ui| {
                            if r.decision == "ask" {
                                for (label, value) in [
                                    ("Allow once", "once"),
                                    ("Allow for session", "allow"),
                                    ("Deny", "deny"),
                                ] {
                                    if ui.button(label).clicked() {
                                        decision = Some((r.id.clone(), value));
                                    }
                                }
                            }
                            if ui.button("Revoke connection grants").clicked() {
                                decision = Some((r.client.clone(), "revoke"));
                            }
                        });
                    });
                }
            });
        if let Some((id, value)) = decision {
            self.message.clear();
            self.task(move |b| {
                if value == "revoke" {
                    b.revoke(&id)
                } else {
                    b.decide(&id, value)
                }
            });
        }
    }
}
