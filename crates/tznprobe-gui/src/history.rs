use crate::theme::{self, Tone};
use eframe::egui;
use std::sync::mpsc;
use tznprobe_core::history::{History, Recording};

type Page = (Vec<Recording>, String, String);
#[derive(Default)]
pub struct Timeline {
    pub ask: Option<String>,
    analysis: crate::analysis::View,
    loaded: bool,
    page: Page,
    pending: Option<mpsc::Receiver<anyhow::Result<Page>>>,
    error: String,
    confirm: bool,
    filter: String,
}
impl Timeline {
    /// For the smoke test: draw the view without opening the history store.
    pub fn offline() -> Self {
        Self {
            loaded: true,
            ..Default::default()
        }
    }
    /// Reload the list and the selected recording.
    pub fn open(&mut self) {
        self.load(self.page.1.clone(), |_, _| Ok(()));
    }
    fn load(
        &mut self,
        id: String,
        action: impl FnOnce(&mut History, &str) -> anyhow::Result<()> + Send + 'static,
    ) {
        if self.pending.is_some() {
            return;
        }
        self.confirm = false;
        self.error.clear();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send((|| {
                let mut h = History::open()?;
                action(&mut h, &id)?;
                let list = h.list()?;
                let mut text = String::new();
                if !id.is_empty() {
                    let start = h.tail_cursor(&id, 64)?;
                    let mut previous = None;
                    for row in h.read(&id, start, 64)? {
                        if previous.is_some_and(|g| g != row.generation) || row.dropped > 0 {
                            text.push_str("\n[gap]\n");
                        }
                        previous = Some(row.generation);
                        text.push_str(&String::from_utf8_lossy(&row.data));
                    }
                }
                Ok((list, id, text))
            })());
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
                result => {
                    self.pending = None;
                    self.loaded = true;
                    match result {
                        Ok(Ok(page)) => self.page = page,
                        Ok(Err(e)) => self.error = e.to_string(),
                        Err(_) => self.error = "The history reader stopped.".into(),
                    }
                }
            }
        }
    }
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            "Recordings",
            "What your targets printed, saved on this computer for 7 days or 1 GiB.",
        );
        if !self.loaded && self.pending.is_none() {
            self.open();
        }
        if !self.error.is_empty() {
            theme::alert(ui, Tone::Danger, "Couldn't load recordings", &self.error);
        }
        let busy = self.pending.is_some();
        ui.horizontal(|ui| {
            if theme::secondary(ui, "Refresh", !busy).clicked() {
                self.open();
            }
            if busy {
                ui.spinner();
                ui.label("Loading…");
            }
        });
        if self.loaded && self.page.0.is_empty() && self.error.is_empty() {
            theme::empty_state(
                ui,
                "No recordings yet",
                "Open a terminal without Private session. What the target prints is saved here.",
            );
            return;
        }
        let mut selection = None;
        theme::card(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(176.)
                .id_salt("recordings")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for r in &self.page.0 {
                        ui.horizontal(|ui| {
                            let label = format!(
                                "{}    {} · UART{} · {}",
                                theme::timestamp(r.started),
                                r.probe,
                                r.uart,
                                link(&r.transport)
                            );
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::selectable(self.page.1 == r.id, label),
                                )
                                .clicked()
                            {
                                selection = Some(r.id.clone());
                            }
                            if r.ended.is_none() {
                                theme::badge(
                                    ui,
                                    if r.paused { "Paused" } else { "Recording" },
                                    if r.paused {
                                        Tone::Warning
                                    } else {
                                        Tone::Success
                                    },
                                );
                            }
                            if r.pinned {
                                theme::badge(ui, "Pinned", Tone::Info);
                            }
                            if r.truncated {
                                theme::badge(ui, "Incomplete", Tone::Warning);
                            }
                        });
                    }
                });
        });
        if let Some(id) = selection {
            self.load(id, |_, _| Ok(()));
        }
        let id = self.page.1.clone();
        let Some((pinned, paused, active, started)) = self
            .page
            .0
            .iter()
            .find(|r| r.id == id)
            .map(|r| (r.pinned, r.paused, r.ended.is_none(), r.started))
        else {
            theme::empty_state(
                ui,
                "Select a recording",
                "Its latest output, boot analysis and actions appear here.",
            );
            return;
        };
        ui.add_space(4.);
        theme::card(ui, |ui| {
            ui.label(theme::strong(theme::timestamp(started)).size(16.));
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("ID {id}"))
                        .monospace()
                        .size(12.)
                        .color(theme::of(ui).text_secondary),
                );
                if ui.small_button("Copy ID").clicked() {
                    ui.ctx().copy_text(id.clone());
                }
            });
            ui.horizontal_wrapped(|ui| {
                if theme::secondary(ui, "Ask about this recording", !busy).clicked() {
                    self.ask = Some(id.clone());
                }
                if theme::secondary(ui, if pinned { "Unpin" } else { "Pin" }, !busy).clicked() {
                    self.load(id.clone(), move |h, k| h.pin(k, !pinned));
                }
                if active
                    && theme::secondary(
                        ui,
                        if paused {
                            "Resume recording"
                        } else {
                            "Pause recording"
                        },
                        !busy,
                    )
                    .clicked()
                {
                    self.load(id.clone(), move |h, k| h.pause(k, !paused));
                }
                if theme::secondary(ui, "Delete…", !busy).clicked() {
                    self.confirm = true;
                }
            });
            ui.separator();
            self.analysis.show(ui, &id);
            ui.separator();
            theme::section(ui, "Latest output · up to 64 blocks");
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Show only lines that contain…")
                    .desired_width(320.),
            );
            let shown = self
                .page
                .2
                .lines()
                .filter(|l| l.contains(&self.filter))
                .take(500)
                .collect::<Vec<_>>()
                .join("\n");
            if shown.is_empty() {
                ui.label(if self.filter.is_empty() {
                    "This recording has no saved output."
                } else {
                    "No line contains this text."
                });
            } else {
                theme::code_block(ui, "output", &shown, 260.);
            }
        });
        if self.confirm {
            let message = if active {
                "Its saved output is removed and nothing more is saved from the running session. This cannot be undone."
            } else {
                "Its saved output is removed from this computer. This cannot be undone."
            };
            match theme::confirm(
                ui.ctx(),
                &format!("Delete the recording from {}?", theme::timestamp(started)),
                message,
                "Delete recording",
            ) {
                Some(true) => {
                    let id = id.clone();
                    self.load(String::new(), move |h, _| h.delete(&id));
                }
                Some(false) => self.confirm = false,
                None => {}
            }
        }
    }
}

/// The link as the rest of the app names it.
pub fn link(transport: &str) -> &str {
    match transport {
        "usb" => "USB",
        "wifi" => "Wi-Fi",
        other => other,
    }
}
