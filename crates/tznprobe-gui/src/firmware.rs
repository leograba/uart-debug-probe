use crate::theme;
use anyhow::Result;
use eframe::egui::{self, RichText, Ui};
use std::{path::PathBuf, sync::mpsc, thread};
use tznprobe_firmware::{
    self as fw, Approval, Image, Installed, Progress, Recovery, Release, Target,
};

enum Event {
    Message(String),
    Release(Box<Release>),
    Drives(Vec<Recovery>),
    Probe(Installed),
    Plan(Box<Plan>),
    Complete(String),
}
struct Plan {
    target: Target,
    image: Option<Image>,
    approval: Approval,
}

#[derive(Default)]
pub struct Panel {
    pub visible: bool,
    esp: bool,
    job: Option<(Progress, mpsc::Receiver<Result<Event>>)>,
    serial: String,
    installed: Option<Installed>,
    release: Option<Release>,
    drives: Vec<Recovery>,
    manual: Option<Recovery>,
    file: Option<PathBuf>,
    custom: bool,
    plan: Option<Box<Plan>>,
    status: String,
    error: bool,
}

impl Panel {
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.plan.is_some()
    }
    fn start(&mut self, work: impl FnOnce(&Progress) -> Result<Event> + Send + 'static) {
        self.error = false;
        self.status = "Checking…".into();
        let (tx, rx) = mpsc::channel();
        let updates = tx.clone();
        let progress = Progress::new(move |s| {
            let _ = updates.send(Ok(Event::Message(s.into())));
        });
        self.job = Some((progress.control(), rx));
        thread::spawn(move || {
            let _ = tx.send(work(&progress));
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some((p, rx)) = &self.job {
            if ctx.input(|i| i.viewport().close_requested()) && !p.cancel() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            loop {
                let event = match rx.try_recv() {
                    Ok(v) => v,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => Err(anyhow::anyhow!(
                        "Worker stopped. Verify device state before retrying."
                    )),
                };
                self.status = match event {
                    Ok(Event::Message(msg)) => {
                        self.status = msg;
                        continue;
                    }
                    Ok(Event::Release(r)) => {
                        self.release = Some(*r);
                        "Checked stable releases".into()
                    }
                    Ok(Event::Drives(drives)) => {
                        self.drives = drives;
                        self.manual = None;
                        if self.drives.is_empty() {
                            "No recovery devices found".into()
                        } else {
                            "Select the recovery device for your probe".into()
                        }
                    }
                    Ok(Event::Probe(i)) => {
                        self.installed = Some(i);
                        "Read installed firmware over USB".into()
                    }
                    Ok(Event::Plan(plan)) => {
                        self.plan = Some(plan);
                        "Review the operation before continuing".into()
                    }
                    Ok(Event::Complete(s)) => s,
                    Err(e) => {
                        self.error = true;
                        format!("{e:#}")
                    }
                };
                self.job = None;
                break;
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, serial: &str, is_s3: bool) {
        if self.serial != serial && !self.busy() {
            self.serial = serial.into();
            self.esp = is_s3;
            self.release = None;
            self.file = None;
            self.installed = None;
            self.manual = None;
        }
        let t = theme::of(ui);
        ui.add_space(14.);
        ui.heading(theme::strong("Probe firmware").size(24.));
        ui.label(RichText::new("Pico W  ·  ESP32-S3 N16R8  ·  USB only").color(t.text_secondary));
        ui.add_space(8.);
        ui.colored_label(t.warning_text, fw::EVALUATION.trim());
        if let Some((p, _)) = &self.job {
            ui.horizontal(|ui| {
                ui.spinner();
                if !p.locked() && ui.button("Cancel").clicked() {
                    p.cancel();
                }
            });
        }
        if !self.status.is_empty() {
            ui.colored_label(
                if self.error { t.danger_text } else { t.text },
                &self.status,
            );
        }
        if self.plan.is_some() {
            self.confirm(ui);
            return;
        }
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.add_space(10.);
            theme::section(ui, "Installed on the selected probe");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!serial.is_empty(), egui::Button::new("Read over USB"))
                    .clicked()
                {
                    let id = serial.to_owned();
                    self.installed = None;
                    self.start(move |_| Ok(Event::Probe(fw::installed(Some(&id))?)));
                }
                if let Some(i) = &self.installed {
                    ui.label(format!("{} · {} · {}", i.version, i.variant, i.revision));
                } else {
                    ui.label(if serial.is_empty() {
                        "Select a connected probe, or use recovery below."
                    } else {
                        "Read the current version before checking for updates."
                    });
                }
            });
            ui.add_space(10.);
            theme::section(ui, "Latest compatible release");
            if let Some(v) = &self.manual {
                self.esp = v.esp()
            } else if serial.is_empty() {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.esp, false, "Pico W");
                    ui.selectable_value(&mut self.esp, true, "ESP32-S3 N16R8");
                });
            } else {
                self.esp = is_s3;
            }
            let esp = self.esp;
            if self
                .release
                .as_ref()
                .is_some_and(|r| r.firmware.esp() != esp)
            {
                self.release = None;
            }

            ui.horizontal_wrapped(|ui| {
                if ui.button("Check for updates").clicked() {
                    self.start(move |p| Ok(Event::Release(Box::new(fw::latest_for(p, esp)?))));
                }
                if let Some(r) = self.release.clone() {
                    ui.strong(r.firmware.version.to_string());
                    if let Some(i) = &self.installed {
                        ui.label(i.comparison(&r.firmware));
                    }
                    ui.hyperlink_to("Release notes", &r.notes);
                    if ui.button("Download…").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name(r.firmware.filename())
                            .save_file()
                    {
                        self.start(move |p| {
                            let (_, saved) = r.download(Some(&path), p)?;
                            Ok(Event::Complete(format!(
                                "Verified and saved {}",
                                saved.display()
                            )))
                        });
                    }
                }
            });
            ui.add_space(12.);
            ui.separator();
            theme::section(ui, "Install firmware");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(self.file.is_none(), "Latest stable")
                    .clicked()
                {
                    self.file = None;
                    self.custom = false;
                }
                if ui.button("Choose firmware…").clicked()
                    && let Some(f) = rfd::FileDialog::new()
                        .add_filter("Firmware", &["uf2", "bin"])
                        .pick_file()
                {
                    self.file = Some(f);
                    self.custom = false;
                }
                if let Some(file) = &self.file {
                    ui.label(file.display().to_string());
                }
            });
            if self.file.is_some() {
                theme::checkbox(
                    ui,
                    &mut self.custom,
                    "Trust a custom tznprobe build and its JSON (skip official release check)",
                );
            }
            if let Some(v) = &self.manual {
                ui.label(format!("Recovery drive at {}", v.location));
                if ui.button("Switch to selected USB probe").clicked() {
                    self.manual = None;
                }
            } else if !serial.is_empty() {
                ui.label(format!("Selected USB probe · {serial}"));
            }
            ui.horizontal_wrapped(|ui| {
                let ready = self.manual.is_some() || !serial.is_empty();
                ui.add_enabled_ui(ready, |ui| {
                    if theme::primary(ui, "Review flash", None).clicked() {
                        self.prepare(false);
                    }
                });
                if ui
                    .add_enabled(
                        self.manual.is_none() && !serial.is_empty(),
                        egui::Button::new("Enter recovery…"),
                    )
                    .clicked()
                {
                    self.prepare(true);
                }
            });
            ui.add_space(12.);
            ui.separator();
            theme::section(ui, "Manual recovery");
            ui.horizontal_top(|ui| {
                if !esp {
                    board(ui);
                }
                ui.vertical(|ui| {
                    let steps: &[&str] = if esp { &fw::ESP_STEPS } else { &fw::STEPS };
                    for (n, s) in steps.iter().enumerate() {
                        ui.label(format!("{}. {s}", n + 1));
                    }
                });
            });
            if ui.button("Refresh recovery devices").clicked() {
                self.manual = None;
                self.drives.clear();
                self.start(|_| Ok(Event::Drives(fw::recovery()?)));
            }
            for v in &self.drives {
                ui.selectable_value(
                    &mut self.manual,
                    Some(v.clone()),
                    format!("{} · {}", v.location, v.root.display()),
                );
            }
        });
    }
    fn prepare(&mut self, bootsel: bool) {
        let (manual, id, file, custom, release) = (
            self.manual.clone(),
            self.serial.clone(),
            self.file.clone(),
            self.custom,
            self.release.clone(),
        );
        self.start(move |p| {
            let target = match manual {
                Some(v) => Target::Manual(v),
                None => Target::Running(fw::installed(Some(&id))?),
            };
            let image = if bootsel {
                None
            } else if let Some(path) = file {
                Some(Image::load(&path, custom, p)?)
            } else {
                let r = match release {
                    Some(r) if r.firmware.esp() == target.esp() => r,
                    _ => fw::latest_for(p, target.esp())?,
                };
                Some(r.download(None, p)?.0)
            };
            target.preflight()?;
            Ok(Event::Plan(Box::new(Plan {
                target,
                image,
                approval: Approval::default(),
            })))
        });
    }
    fn confirm(&mut self, ui: &mut Ui) {
        let plan = self.plan.as_mut().unwrap();
        ui.add_space(18.);
        ui.strong(plan.target.description());
        let t = theme::of(ui);
        ui.colored_label(t.warning_text,"Check the board model and USB location. Disconnect targets first. All USB and Wi-Fi sessions will stop. Keep USB connected throughout the operation.");
        let mut ready = true;
        let label = if let Some(image) = &plan.image {
            let m = image.metadata();
            ui.heading(format!(
                "Install {} firmware {} · {}",
                m.label(),
                m.version,
                m.revision
            ));
            if image.custom() {
                ui.colored_label(
                    t.danger_text,
                    "Custom build. Only continue if you trust its source.",
                );
            }
            ui.monospace(format!("SHA-256 {}", m.sha256));
            match &plan.target {
                Target::Manual(v) if v.esp() => {
                    theme::checkbox(
                        ui,
                        &mut plan.approval.esp32s3,
                        "I verified the ESP32-S3 N16R8 on native USB. Installed version unknown.",
                    );
                }
                Target::Manual(_) => {
                    theme::checkbox(
                        ui,
                        &mut plan.approval.pico_w,
                        "I verified the original Pico W (RP2040). Installed version unknown.",
                    );
                }
                Target::Running(i) if i.version == m.version => {
                    theme::checkbox(
                        ui,
                        &mut plan.approval.reinstall,
                        "Reinstall the same firmware version",
                    );
                }
                Target::Running(i) if i.version > m.version => {
                    theme::checkbox(
                        ui,
                        &mut plan.approval.downgrade,
                        "Allow downgrade to this older version",
                    );
                }
                _ => {}
            }
            if let Err(e) = plan.approval.validate(&plan.target, m) {
                ready = false;
                ui.colored_label(t.warning_text, e.to_string());
            }
            "Flash device"
        } else {
            "Restart in recovery"
        };
        ui.horizontal(|ui| {
            if theme::danger(ui, label, ready).clicked() {
                let plan = *self.plan.take().unwrap();
                self.installed = None;
                self.manual = None;
                self.drives.clear();
                self.start(move |p| {
                    if let Some(image) = plan.image {
                        let installed = plan.target.flash(image, plan.approval, p)?;
                        Ok(Event::Complete(format!(
                            "Verified firmware {} ({}) on USB {}",
                            installed.version, installed.revision, installed.serial
                        )))
                    } else if let Target::Running(i) = plan.target {
                        Ok(Event::Drives(vec![i.bootsel(p)?]))
                    } else {
                        anyhow::bail!("select a running USB probe")
                    }
                });
            } else if ui.button("Cancel").clicked() {
                self.plan = None;
                self.status.clear();
            }
        });
    }
}

fn board(ui: &mut Ui) {
    use egui::{Rect, vec2};
    let t = theme::of(ui);
    let (r, _) = ui.allocate_exact_size(vec2(128., 148.), egui::Sense::hover());
    let at = |x, y| r.min + vec2(x, y);
    let rect = |x, y, w, h| Rect::from_min_size(at(x, y), vec2(w, h));
    let p = ui.painter();
    p.rect_filled(rect(9., 10., 54., 131.), 5., t.icon_brand);
    for i in 0..20 {
        for x in [11., 57.] {
            p.circle_filled(at(x, 15. + i as f32 * 6.35), 2., t.surface);
        }
    }
    p.rect_filled(rect(25., 4., 22., 16.), 2., t.border_strong);
    p.rect_filled(rect(20., 26., 12., 10.), 2., t.surface);
    p.circle_stroke(at(26., 31.), 9., egui::Stroke::new(2.0_f32, t.warning_text));
    p.line_segment(
        [at(35., 31.), at(96., 31.)],
        egui::Stroke::new(2.0_f32, t.warning_text),
    );
    p.text(
        at(96., 28.),
        egui::Align2::CENTER_BOTTOM,
        "BOOTSEL",
        egui::FontId::proportional(11.),
        t.text,
    );
    p.rect_filled(rect(26., 57., 20., 20.), 2., t.canvas);
    p.rect_filled(rect(18., 88., 36., 33.), 2., t.border);
}

#[test]
fn worker_failure_releases_ui() {
    let mut panel = Panel::default();
    panel.start(|_| panic!("synthetic worker failure"));
    let ctx = egui::Context::default();
    for _ in 0..100 {
        panel.poll(&ctx);
        if !panel.busy() {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!panel.busy() && panel.error);
}
