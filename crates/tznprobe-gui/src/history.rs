use eframe::egui;
use std::sync::mpsc;
use tznprobe_core::history::{History, Recording};

type Page = (Vec<Recording>, String, String);
#[derive(Default)]
pub struct Timeline {
    pub ask: Option<String>,
    analysis: crate::analysis::View,
    visible: bool,
    page: Page,
    pending: Option<mpsc::Receiver<anyhow::Result<Page>>>,
    error: String,
    confirm: bool,
    filter: String,
}
impl Timeline {
    pub fn open(&mut self) {
        self.visible = true;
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
    pub fn show(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
                result => {
                    self.pending = None;
                    match result {
                        Ok(Ok(page)) => self.page = page,
                        Ok(Err(e)) => self.error = e.to_string(),
                        Err(_) => self.error = "History worker stopped".into(),
                    }
                }
            }
        }
        let mut visible = self.visible;
        egui::Window::new("Receive history")
            .open(&mut visible)
            .default_width(620.)
            .show(ctx, |ui| {
                ui.add_enabled_ui(self.pending.is_none(), |ui| {
                    if ui.button("Refresh").clicked() {
                        self.open();
                    }
                    if !self.error.is_empty() {
                        ui.label(&self.error);
                    }
                    let mut selection = None;
                    egui::ScrollArea::vertical()
                        .max_height(150.)
                        .id_salt("sessions")
                        .show(ui, |ui| {
                            for r in &self.page.0 {
                                let label = format!(
                                    "{} · UART{} · {} · {} µs UTC{}{}",
                                    r.probe,
                                    r.uart,
                                    r.transport,
                                    r.started,
                                    if r.pinned { " · pinned" } else { "" },
                                    if r.truncated { " · incomplete" } else { "" }
                                );
                                if ui.selectable_label(self.page.1 == r.id, label).clicked() {
                                    selection = Some(r.id.clone());
                                }
                            }
                        });
                    if let Some(id) = selection {
                        self.load(id, |_, _| Ok(()));
                    }
                    let id = self.page.1.clone();
                    if let Some((pinned, paused, active)) = self
                        .page
                        .0
                        .iter()
                        .find(|r| r.id == id)
                        .map(|r| (r.pinned, r.paused, r.ended.is_none()))
                    {
                        ui.horizontal(|ui| {
                            if ui.button(if pinned { "Unpin" } else { "Pin" }).clicked() {
                                self.load(id.clone(), move |h, k| h.pin(k, !pinned));
                            }
                            if active
                                && ui.button(if paused { "Resume" } else { "Pause" }).clicked()
                            {
                                self.load(id.clone(), move |h, k| h.pause(k, !paused));
                            }
                            if ui
                                .button(if self.confirm {
                                    "Confirm deletion"
                                } else {
                                    "Delete"
                                })
                                .clicked()
                            {
                                if self.confirm {
                                    let id = id.clone();
                                    self.load(String::new(), move |h, _| h.delete(&id));
                                } else {
                                    self.confirm = true;
                                }
                            }
                        });
                        self.analysis.show(ui, &id);
                        if ui.button("Ask about this recording").clicked() {
                            self.ask = Some(id.clone());
                        }
                        ui.label("Latest 64 blocks · Filter lines");
                        ui.text_edit_singleline(&mut self.filter);
                        egui::ScrollArea::both().max_height(280.).show(ui, |ui| {
                            for line in self
                                .page
                                .2
                                .lines()
                                .filter(|l| l.contains(&self.filter))
                                .take(500)
                            {
                                ui.monospace(line);
                            }
                        });
                    }
                });
            });
        self.visible = visible;
    }
}
