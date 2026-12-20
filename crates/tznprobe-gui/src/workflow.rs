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
    pub visible: bool,
    source: String,
    prepared: Option<Run>,
    status: String,
    stop: Arc<AtomicBool>,
    worker: Option<mpsc::Receiver<Report>>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
impl Panel {
    pub fn show(&mut self, ctx: &egui::Context, via: Via, private: bool) {
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(r) => {
                    self.status = format!(
                        "{} steps · {} ms · {} bytes · {}\n{}",
                        r.completed,
                        r.elapsed_ms,
                        r.received,
                        r.error.as_deref().unwrap_or("Passed"),
                        r.recording.unwrap_or_default()
                    );
                    self.worker = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
                Err(_) => {
                    self.worker = None;
                    self.status = "Workflow stopped".into();
                }
            }
        }
        egui::Window::new("Target workflow").open(&mut self.visible).default_width(510.).show(ctx,|ui|{
            if self.worker.is_some(){
                ui.spinner();
                if ui.button("Cancel remaining steps").clicked(){self.stop.store(true,Ordering::Relaxed);}
            } else if let Some(run)=&self.prepared{
                ui.label("Check the resolved probe and wiring. Reset and power button pulses can interrupt equipment.");
                egui::ScrollArea::vertical().max_height(240.).show(ui,|ui|{ui.monospace(run.preview());});
                ui.horizontal(|ui|{
                    if ui.button("Edit").clicked(){self.prepared=None;}
                    else if ui.button("Run once").clicked(){
                        let run=self.prepared.take().unwrap();
                        let (tx,rx)=mpsc::channel();
                        self.worker=Some(rx);
                        self.stop=Arc::default();
                        let stop=self.stop.clone();
                        std::thread::spawn(move||{let _=tx.send(run.execute(&||stop.load(Ordering::Relaxed)));});
                    }
                });
            } else {
                ui.label("The installed target selects the probe and UART. Choose transport and recording in the sidebar.");
                ui.horizontal(|ui|{
                    if ui.button("Example").clicked(){self.source=EXAMPLE.into();}
                    if ui.button("Open TOML").clicked() && let Some(path)=rfd::FileDialog::new().add_filter("Workflow",&["toml"]).pick_file(){
                        match Plan::load(&path).and_then(|p|p.to_toml()){
                            Ok(text)=>{self.source=text;self.status.clear();}
                            Err(e)=>self.status=e.to_string(),
                        }
                    }
                });
                egui::ScrollArea::vertical().max_height(220.).show(ui,|ui|{
                    ui.add(egui::TextEdit::multiline(&mut self.source).code_editor().desired_rows(9));
                });
                ui.label("Steps can send, expect, wait for ready, or pulse reset or power_button.");
                if ui.button("Review actions").clicked(){
                    self.status.clear();
                    match Plan::parse(&self.source).and_then(|p|p.prepare(via,private)){
                        Ok(run)=>self.prepared=Some(run),
                        Err(e)=>self.status=e.to_string(),
                    }
                }
            }
            if !self.status.is_empty(){ui.monospace(&self.status);}
        });
        if !self.visible {
            self.stop.store(true, Ordering::Relaxed);
            self.prepared = None;
        }
    }
}
