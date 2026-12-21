use crate::theme::{self, Tone};
use eframe::egui;
use std::{
    collections::VecDeque,
    sync::mpsc,
    time::{Duration, Instant},
};
use tznprobe_agents::{
    policy::{Broker, Grant, Request},
    setup,
};
use tznprobe_core::history::now_us;

/// A request waits this long for an answer, and a session grant lasts this long.
const ASK_US: i64 = 30_000_000;

/// Display names in the order of `setup::CLIENTS`.
fn client_name(id: &str) -> &str {
    match id {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "hermes" => "Hermes",
        "pi" => "Pi",
        "command-code" => "Command Code",
        "cline" => "Cline",
        other => other,
    }
}
fn sentence(text: &str) -> String {
    let mut c = text.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}
/// The outcome of a request in the words of the buttons that decide it.
fn outcome(decision: &str) -> (&'static str, Tone) {
    match decision {
        "ask" => ("Waiting", Tone::Info),
        "once" | "used-once" => ("Allowed once", Tone::Success),
        "allow" | "used-allow" => ("Allowed for 1 hour", Tone::Success),
        "granted" | "used-granted" => ("Covered by a grant", Tone::Success),
        "deny" => ("Denied", Tone::Danger),
        "revoked" => ("Revoked", Tone::Danger),
        "expired" => ("Not answered", Tone::Neutral),
        _ => ("Unknown", Tone::Neutral),
    }
}

/// What registering would do: where the agent is, the command it will start, a notice.
struct Preview {
    resolved: Option<String>,
    command: String,
    notice: String,
}

/// What the operator asked for. The list is read again after each one.
enum Action {
    Refresh,
    Decide(String, &'static str),
    Revoke(String),
}
/// The action, its own outcome, then the list as read afterwards.
type Outcome = (
    Action,
    Result<(), String>,
    anyhow::Result<(Vec<Request>, Vec<Grant>)>,
);

#[derive(Default)]
pub struct Panel {
    index: usize,
    /// The registration preview of the selected agent, read once per selection.
    preview: Option<(usize, Result<Preview, String>)>,
    registration: Option<mpsc::Receiver<(usize, anyhow::Result<&'static str>)>>,
    registered: Option<(usize, Result<&'static str, String>)>,
    remove: bool,
    items: Vec<Request>,
    grants: Vec<Grant>,
    audit: bool,
    updated: Option<Instant>,
    /// The list could not be read. Cleared by the next good read.
    error: String,
    /// Decisions or revokes that failed. They stay until the next action.
    failed: Vec<(&'static str, String)>,
    revoke: Option<String>,
    queued: VecDeque<Action>,
    /// A decision or revoke is running.
    acting: bool,
    pending: Option<mpsc::Receiver<Outcome>>,
}

impl Panel {
    /// Requests waiting for an answer.
    pub fn waiting(&self) -> usize {
        let now = now_us();
        self.items
            .iter()
            .filter(|r| r.decision == "ask" && now - r.created < ASK_US)
            .count()
    }
    /// Decisions run in the order given, each after the list reader is idle.
    fn act(&mut self, action: Action) {
        if !self.acting && self.queued.is_empty() {
            self.failed.clear();
        }
        self.queued.push_back(action);
    }
    fn task(&mut self, action: Action) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.acting = !matches!(action, Action::Refresh);
        std::thread::spawn(move || {
            let mut broker = Broker::open();
            let acted = match (&mut broker, &action) {
                (Err(e), _) => Err(anyhow::anyhow!("{e}")),
                (Ok(_), Action::Refresh) => Ok(()),
                (Ok(b), Action::Decide(id, choice)) => b.decide(id, choice),
                (Ok(b), Action::Revoke(client)) => b.revoke(client),
            }
            .map_err(|e| e.to_string());
            let list = broker.and_then(|b| Ok((b.list(true)?, b.grants()?)));
            let _ = tx.send((action, acted, list));
        });
    }
    /// Keeps the list fresh in every view, so the navigation can show what waits.
    pub fn poll(&mut self) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((action, acted, list)) => {
                    self.pending = None;
                    self.acting = false;
                    self.updated = Some(Instant::now());
                    match (action, acted) {
                        (Action::Revoke(_), Err(e)) => {
                            self.failed.push((
                                "Access wasn't revoked",
                                format!("{e}. The connection keeps its grants. Try again"),
                            ));
                        }
                        (Action::Decide(..), Err(e)) => {
                            self.failed.push((
                                "Your answer wasn't recorded",
                                format!("{e}. The agent may have to ask again"),
                            ));
                        }
                        _ => {}
                    }
                    match list {
                        Ok((items, grants)) => {
                            self.items = items;
                            self.grants = grants;
                            self.error.clear();
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    if self.acting {
                        self.failed.push((
                            "The outcome is unknown",
                            "The permission worker stopped. Check the list below and repeat the action if needed".into(),
                        ));
                    }
                    self.acting = false;
                    self.updated = Some(Instant::now());
                    self.error = "The permission reader stopped.".into();
                }
                _ => {}
            }
        }
        if let Some(rx) = &self.registration {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    self.registration = None;
                    self.preview = None;
                    self.registered = Some(match result {
                        Ok((index, done)) => (index, done.map_err(|e| e.to_string())),
                        Err(_) => (
                            self.index,
                            Err("The registration stopped before it finished.".into()),
                        ),
                    });
                }
            }
        }
        if self.pending.is_none() {
            if let Some(action) = self.queued.pop_front() {
                self.task(action);
            } else if self
                .updated
                .is_none_or(|at| at.elapsed() > Duration::from_secs(1))
            {
                self.task(Action::Refresh);
            }
        }
    }
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        theme::page_header(
            ui,
            "Coding agents",
            "An agent reads a recording or writes to a target only after you allow it, here or on the command line.",
        );
        if !self.error.is_empty() {
            theme::alert(ui, Tone::Danger, "Couldn't read permissions", &self.error);
        }
        for (title, message) in &self.failed {
            theme::alert(ui, Tone::Danger, title, &format!("{message}."));
        }
        self.requests(ui);
        ui.add_space(8.);
        self.connections(ui);
        ui.add_space(8.);
        self.setup(ui);
        ui.add_space(8.);
        theme::checkbox(ui, &mut self.audit, "Show recent decisions");
        if self.audit {
            self.decisions(ui);
        }
        ui.add_space(14.);
        if let Some(client) = self.revoke.clone() {
            match theme::confirm(
                ui.ctx(),
                "Revoke this connection's access?",
                &format!(
                    "The grants of {} end now and its waiting requests are refused. The agent has to ask again.",
                    self.who(&client)
                ),
                "Revoke access",
            ) {
                Some(true) => {
                    self.revoke = None;
                    self.act(Action::Revoke(client));
                }
                Some(false) => self.revoke = None,
                None => {}
            }
        }
    }

    fn requests(&mut self, ui: &mut egui::Ui) {
        let now = now_us();
        // Oldest first: a new request is added below and moves no button.
        let waiting: Vec<&Request> = self
            .items
            .iter()
            .rev()
            .filter(|r| r.decision == "ask" && now - r.created < ASK_US)
            .collect();
        theme::section(ui, "Waiting for you");
        if waiting.is_empty() {
            theme::card(ui, |ui| {
                theme::empty_state(
                    ui,
                    "No requests waiting",
                    "A request appears here when an agent asks. It waits 30 seconds for your answer.",
                );
            });
            return;
        }
        let busy = self.acting || !self.queued.is_empty();
        let mut decision = None;
        for r in waiting {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::strong(sentence(&r.action)).size(16.));
                    let left = (ASK_US - (now - r.created)) / 1_000_000;
                    theme::badge(ui, &format!("{left} s left"), Tone::Warning);
                });
                ui.label(format!("Source: {}", r.scope));
                ui.label(
                    egui::RichText::new(if r.agent.is_empty() {
                        format!("From connection {}, which gave no name", r.client)
                    } else {
                        format!(
                            "From an agent that calls itself {} · connection {}",
                            r.agent, r.client
                        )
                    })
                    .size(12.)
                    .color(theme::of(ui).text_secondary),
                );
                if !r.preview.is_empty() {
                    theme::code_block(ui, &r.id, &r.preview, 140.);
                }
                ui.label(
                    egui::RichText::new(
                        "Allow for 1 hour covers this connection, action and source only. \
                         A repeated write must send the same bytes. Output may contain secrets.",
                    )
                    .size(12.)
                    .color(theme::of(ui).text_secondary),
                );
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        if theme::secondary(ui, "Deny", true).clicked() {
                            decision = Some((r.id.clone(), "deny"));
                        }
                        if theme::secondary(ui, "Allow for 1 hour", true).clicked() {
                            decision = Some((r.id.clone(), "allow"));
                        }
                        if theme::primary(ui, "Allow once", None).clicked() {
                            decision = Some((r.id.clone(), "once"));
                        }
                    });
                });
            });
        }
        if let Some((id, value)) = decision {
            self.act(Action::Decide(id, value));
        }
    }

    /// The name an agent gave for a connection, with the connection for certainty.
    fn who(&self, client: &str) -> String {
        let name = self
            .grants
            .iter()
            .map(|g| (&g.client, &g.agent))
            .chain(self.items.iter().map(|r| (&r.client, &r.agent)))
            .find(|(c, name)| *c == client && !name.is_empty())
            .map(|(_, name)| name.as_str());
        match name {
            Some(name) => format!("{name} (connection {client})"),
            None => format!("connection {client}"),
        }
    }
    /// Grants in force, as the broker holds them, grouped by connection.
    fn connections(&mut self, ui: &mut egui::Ui) {
        if self.grants.is_empty() {
            return;
        }
        theme::section(ui, "Allowed without asking");
        let mut revoke = None;
        let mut clients: Vec<&str> = vec![];
        for g in &self.grants {
            if !clients.contains(&g.client.as_str()) {
                clients.push(&g.client);
            }
        }
        for client in clients {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let name = self
                        .grants
                        .iter()
                        .find(|g| g.client == client && !g.agent.is_empty())
                        .map_or("Unnamed agent", |g| g.agent.as_str());
                    ui.label(theme::strong(name));
                    ui.label(
                        egui::RichText::new(format!("connection {client}"))
                            .size(12.)
                            .color(theme::of(ui).text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Revoke access…").clicked() {
                            revoke = Some(client.to_string());
                        }
                    });
                });
                egui::Grid::new(("grants", client))
                    .num_columns(3)
                    .spacing([16., 4.])
                    .show(ui, |ui| {
                        for g in self.grants.iter().filter(|g| g.client == client) {
                            ui.label(sentence(&g.action));
                            ui.label(&g.scope);
                            ui.label(format!("until {}", theme::clock(g.until_us)));
                            ui.end_row();
                        }
                    });
            });
        }
        if revoke.is_some() {
            self.revoke = revoke;
        }
    }

    fn decisions(&self, ui: &mut egui::Ui) {
        let done: Vec<&Request> = self.items.iter().filter(|r| r.decision != "ask").collect();
        theme::card(ui, |ui| {
            if done.is_empty() {
                ui.label("No decisions yet.");
            }
            egui::Grid::new("decisions")
                .num_columns(5)
                .spacing([16., 6.])
                .show(ui, |ui| {
                    for r in &done {
                        ui.label(theme::timestamp(r.created));
                        let (text, tone) = outcome(&r.decision);
                        ui.horizontal(|ui| theme::badge(ui, text, tone));
                        ui.label(sentence(&r.action));
                        ui.label(&r.scope);
                        ui.label(if r.agent.is_empty() {
                            "Unnamed agent"
                        } else {
                            &r.agent
                        })
                        .on_hover_text(format!("Connection {}", r.client));
                        ui.end_row();
                    }
                });
        });
    }

    fn setup(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Connect an agent");
        let first = self.waiting() == 0;
        theme::card(ui, |ui| {
            ui.label("Registers the tznprobe MCP server in the agent's own user settings.");
            ui.horizontal(|ui| {
                theme::field_label(ui, "Agent");
                egui::ComboBox::from_id_salt("agent-client")
                    .width(180.)
                    .selected_text(client_name(setup::CLIENTS[self.index]))
                    .show_ui(ui, |ui| {
                        for (i, id) in setup::CLIENTS.iter().enumerate() {
                            ui.selectable_value(&mut self.index, i, client_name(id));
                        }
                    });
            });
            let index = self.index;
            let client = setup::CLIENTS[index];
            let name = client_name(client);
            if self.preview.as_ref().is_none_or(|(i, _)| *i != index) {
                let read = setup::configure(client, false, false)
                    .map(|v| {
                        let server = &v["server"];
                        Preview {
                            resolved: v["resolved"].as_str().map(str::to_string),
                            command: std::iter::once(
                                server["command"].as_str().unwrap_or_default(),
                            )
                            .chain(
                                server["args"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|a| a.as_str()),
                            )
                            .map(quoted)
                            .collect::<Vec<_>>()
                            .join(" "),
                            notice: v["notice"].as_str().unwrap_or_default().to_string(),
                        }
                    })
                    .map_err(|e| e.to_string());
                self.preview = Some((index, read));
            }
            let preview = match &self.preview {
                Some((_, Ok(preview))) => preview,
                Some((_, Err(e))) => {
                    theme::alert(ui, Tone::Danger, "Couldn't prepare the registration", e);
                    return;
                }
                None => return,
            };
            match &preview.resolved {
                Some(path) => {
                    ui.label(format!("{name} found at {path}"));
                }
                None => theme::alert(
                    ui,
                    Tone::Warning,
                    &format!("{name} isn't installed"),
                    &format!("Install it so that `{client}` is on your PATH, then come back."),
                ),
            }
            ui.label("The agent will start this command:");
            theme::code_block(ui, "server", &preview.command, 60.);
            if !preview.notice.is_empty() {
                ui.label(
                    egui::RichText::new(&preview.notice)
                        .size(12.)
                        .color(theme::of(ui).text_secondary),
                );
            }
            let idle = self.registration.is_none();
            let mut change = None;
            ui.horizontal_wrapped(|ui| {
                let label = format!("Register with {name}");
                let register = if first {
                    theme::primary(ui, &label, None)
                } else {
                    theme::secondary(ui, &label, true)
                };
                if register.clicked() && idle {
                    change = Some(false);
                }
                if theme::secondary(ui, "Remove registration…", idle).clicked() {
                    self.remove = true;
                }
                if theme::secondary(ui, "Copy agent skill", true)
                    .on_hover_text("Instructions for agents without MCP support")
                    .clicked()
                {
                    ui.ctx().copy_text(tznprobe_agents::SKILL.into());
                }
                if !idle {
                    ui.spinner();
                    ui.label("Updating the agent's settings…");
                }
            });
            if self.remove {
                match theme::confirm(
                    ui.ctx(),
                    &format!("Remove tznprobe from {name}?"),
                    &format!(
                        "This removes the user-level tznprobe MCP entry from {name}. Register again to bring it back."
                    ),
                    "Remove registration",
                ) {
                    Some(true) => {
                        self.remove = false;
                        if idle {
                            change = Some(true);
                        }
                    }
                    Some(false) => self.remove = false,
                    None => {}
                }
            }
            if let Some(remove) = change {
                self.registered = None;
                let (tx, rx) = mpsc::channel();
                self.registration = Some(rx);
                std::thread::spawn(move || {
                    let done = setup::configure(client, true, remove).map(|_| {
                        if remove {
                            "Registration removed. Restart the agent."
                        } else {
                            "Registered. Restart the agent, then ask it to list recordings."
                        }
                    });
                    let _ = tx.send((index, done));
                });
            }
            match &self.registered {
                Some((i, Ok(done))) if *i == index => theme::alert(ui, Tone::Success, done, ""),
                Some((i, Err(e))) if *i == index => theme::alert(
                    ui,
                    Tone::Danger,
                    "The agent's settings weren't changed",
                    &format!("{e}. Check that {name} is installed and try again."),
                ),
                _ => {}
            }
        });
    }
}

/// One argument as a shell would need it written, so spaces stay unambiguous.
fn quoted(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c))
    {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

#[test]
fn every_client_has_a_display_name() {
    for id in setup::CLIENTS {
        assert_ne!(client_name(id), id);
    }
    assert_eq!(sentence("write uart"), "Write uart");
    assert_eq!(outcome("used-allow").0, "Allowed for 1 hour");
    assert_eq!(quoted("/opt/tznprobe"), "/opt/tznprobe");
    assert_eq!(quoted("/my tools/it's"), "'/my tools/it'\\''s'");
}
