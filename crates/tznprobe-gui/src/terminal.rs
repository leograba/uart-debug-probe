use anyhow::{Context, Result};
use eframe::egui::{self, Color32 as C, Event, FontId, Key};
use std::{
    collections::VecDeque,
    io::Write,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Instant,
};
use tznprobe_core::Options;
use vt100::Color;

const BUFFER: usize = 4 * 1024 * 1024;
use crate::theme::{self, TERMINAL_BG as BG, TERMINAL_FG as FG};
enum Update {
    Connected,
    Bytes(Vec<u8>),
    Error(String),
}
fn run(opts: Options, console: bool, tx: &SyncSender<Update>, rx: Receiver<Vec<u8>>) -> Result<()> {
    let mut usb = if console {
        Some(
            opts.profile
                .usb
                .as_ref()
                .context("USB required")?
                .console()?
                .0,
        )
    } else {
        None
    };
    let mut uart = if console {
        None
    } else {
        Some(opts.open("terminal")?)
    };
    tx.send(Update::Connected)?;
    let mut buf = [0; 4096];
    loop {
        match rx.try_recv() {
            Ok(data) => {
                if let Some(p) = &mut uart {
                    p.write(&data)?
                } else {
                    usb.as_mut().unwrap().write_all(&data)?
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => break,
            _ => {}
        }
        let n = if let Some(p) = &mut uart {
            p.read(&mut buf)?
        } else {
            tznprobe_transport::read_some(&mut **usb.as_mut().unwrap(), &mut buf)?
        };
        if n != 0 {
            tx.send(Update::Bytes(buf[..n].to_vec()))?
        }
    }
    Ok(())
}

pub struct Tab {
    focus: bool,
    #[cfg(windows)]
    copy_pending: bool,
    worker: Option<thread::JoinHandle<()>>,
    pub title: String,
    opts: Options,
    console: bool,
    input: Option<SyncSender<Vec<u8>>>,
    output: Option<Receiver<Update>>,
    state: String,
    vt: vt100::Parser,
    log: VecDeque<u8>,
    rx: u64,
    tx: u64,
    start: Instant,
    hex: bool,
    stamp: bool,
    query: String,
    notice: String,
}
impl Tab {
    pub fn open(opts: Options, console: bool) -> Self {
        let role = if console {
            "Console".to_string()
        } else {
            format!(
                "UART{} · {}{}",
                opts.uart,
                crate::theme::link(opts.via()),
                if opts.monitor { " · monitor" } else { "" }
            )
        };
        let mut t = Self {
            focus: true,
            #[cfg(windows)]
            copy_pending: false,
            worker: None,
            title: format!("{} · {role}", opts.profile.alias),
            opts,
            console,
            input: None,
            output: None,
            state: String::new(),
            vt: vt100::Parser::new(24, 80, 3000),
            log: VecDeque::new(),
            rx: 0,
            tx: 0,
            start: Instant::now(),
            hex: false,
            stamp: false,
            query: String::new(),
            notice: String::new(),
        };
        t.connect();
        t
    }
    fn connect(&mut self) {
        let (input, queue) = mpsc::sync_channel(64);
        let (out, output) = mpsc::sync_channel(128);
        let (opts, console) = (self.opts.clone(), self.console);
        self.input = Some(input);
        self.output = Some(output);
        self.state = "Connecting…".into();
        self.focus = true;
        let previous = self.worker.take();
        self.worker = Some(thread::spawn(move || {
            if let Some(prev) = previous {
                let _ = prev.join();
            }
            if let Err(e) = run(opts, console, &out, queue) {
                let _ = out.send(Update::Error(format!("{e:#}")));
            }
        }));
    }
    fn disconnect(&mut self) {
        self.input = None;
        self.output = None;
        self.state = "Disconnected".into();
    }
    fn ingest(&mut self, b: &[u8]) {
        self.rx += b.len() as u64;
        let discard = (self.log.len() + b.len()).saturating_sub(BUFFER);
        self.log.drain(..discard);
        self.log.extend(b);
        if self.stamp {
            self.vt
                .process(format!("[{:9.3}] ", self.start.elapsed().as_secs_f64()).as_bytes())
        }
        if self.hex {
            for row in b.chunks(16) {
                self.vt.process(format!("{row:02X?}\r\n").as_bytes())
            }
        } else {
            self.vt.process(b)
        }
    }
    pub fn drain(&mut self) {
        for _ in 0..32 {
            let Some(output) = &self.output else { return };
            match output.try_recv() {
                Ok(Update::Bytes(b)) => self.ingest(&b),
                Ok(Update::Connected) => {
                    self.state = "Connected".into();
                    if self.console {
                        self.send(b"status\r".to_vec());
                    }
                }
                Ok(Update::Error(e)) => {
                    self.disconnect();
                    self.state = e;
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => {
                    self.disconnect();
                    return;
                }
            }
        }
    }
    fn send(&mut self, v: Vec<u8>) {
        if self.opts.monitor && !self.console {
            return;
        }
        if let Some(input) = &self.input {
            let n = v.len();
            if n <= 65536 && input.try_send(v).is_ok() {
                self.tx += n as u64;
                self.notice.clear();
                self.vt.screen_mut().set_scrollback(0)
            } else {
                self.notice = "Input queue full or paste exceeds 64 KiB".into()
            }
        }
    }
    pub fn draw(&mut self, ui: &mut egui::Ui, eol: &str, interactive: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::strong(&self.title).color(ui.visuals().strong_text_color()));
            if self.input.is_some() {
                if ui.button("Disconnect").clicked() {
                    self.disconnect()
                }
            } else if ui.button("Reconnect").clicked() {
                self.connect()
            }
            // A failed session keeps its reason next to the action that retries it.
            let failed = self.input.is_none() && self.state != "Disconnected";
            let t = theme::of(ui);
            ui.colored_label(
                if failed {
                    t.danger_text
                } else {
                    t.text_secondary
                },
                &self.state,
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("RX {}   TX {}", self.rx, self.tx));
            theme::checkbox(ui, &mut self.hex, "Hex");
            theme::checkbox(ui, &mut self.stamp, "Timestamps");
            if ui.button("Copy screen").clicked() {
                ui.ctx().copy_text(self.vt.screen().contents())
            }
            if ui.button("Save log").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("tznprobe.log")
                    .save_file()
            {
                self.notice = match std::fs::write(path, self.log.make_contiguous()) {
                    Ok(_) => "Saved raw log".into(),
                    Err(e) => e.to_string(),
                };
            }
            if ui.button("Clear").clicked() {
                self.log.clear();
                self.vt = vt100::Parser::new(24, 80, 3000);
                self.notice.clear();
            }
            theme::input(
                ui,
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width(105.)
                    .hint_text("Find in log"),
            );
            if !self.query.is_empty() && ui.button("Find").clicked() {
                let log = String::from_utf8_lossy(self.log.make_contiguous());
                self.notice = log
                    .lines()
                    .rev()
                    .find(|line| line.contains(&self.query))
                    .unwrap_or("No match")
                    .chars()
                    .take(180)
                    .collect()
            }
        });
        if self.console {
            ui.horizontal_wrapped(|ui| {
                for cmd in [
                    "status",
                    "sessions",
                    "stats",
                    "wifi status",
                    "wifi led-on",
                    "wifi led-off",
                ] {
                    if ui.button(cmd).clicked() {
                        self.send(format!("{cmd}\r").into_bytes())
                    }
                }
            });
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        let size = ui.available_size();
        let font = FontId::monospace(14.);
        let (cw, ch) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        let dims = (
            ((size.y - 16.) / ch).clamp(2., 120.) as u16,
            ((size.x - 20.) / cw).clamp(10., 240.) as u16,
        );
        if self.vt.screen().size() != dims {
            self.vt.screen_mut().set_size(dims.0, dims.1)
        }
        let (rect, res) = ui.allocate_exact_size(size, egui::Sense::click());
        if res.clicked() {
            res.request_focus();
        }
        if res.hovered() {
            let delta = ui.input(|i| i.raw_scroll_delta.y);
            if delta != 0. {
                let n = (self.vt.screen().scrollback() as i32 + (delta / 5.).round() as i32).max(0);
                self.vt.screen_mut().set_scrollback(n as usize);
            }
        }
        if interactive && self.focus {
            res.request_focus();
            self.focus = false;
        }
        #[cfg(windows)]
        if !res.has_focus() {
            self.copy_pending = false;
        }
        if res.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    res.id,
                    egui::EventFilter {
                        tab: true,
                        escape: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                    },
                )
            });
            for e in ui.input(|i| i.events.clone()) {
                // egui-winit emits Copy for Ctrl+Insert and Ctrl+C on Windows.
                // Only the key-up event tells us which key triggered it.
                #[cfg(windows)]
                match &e {
                    Event::Copy => {
                        self.copy_pending = ui.input(|i| i.modifiers.ctrl);
                        continue;
                    }
                    Event::Key {
                        pressed: false,
                        key,
                        ..
                    } if self.copy_pending => {
                        self.copy_pending = false;
                        if *key == Key::C {
                            self.send(vec![3]);
                        }
                        continue;
                    }
                    _ => {}
                }
                if matches!(e, Event::Copy | Event::Cut)
                    && !ui.input(|i| i.modifiers.ctrl && !i.modifiers.shift)
                {
                    continue;
                }
                if let Some(bytes) = key(e, eol) {
                    self.send(bytes)
                }
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8., BG);
        let screen = self.vt.screen();
        let at = |r, c| rect.min + egui::vec2(10. + cw * c as f32, 8. + ch * r as f32);
        for row in 0..dims.0 {
            for col in 0..dims.1 {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                let mut fg = color(cell.fgcolor(), FG);
                let mut bg = color(cell.bgcolor(), BG);
                if cell.inverse() {
                    std::mem::swap(&mut fg, &mut bg)
                }
                let pos = at(row, col);
                if bg != BG {
                    painter.rect_filled(egui::Rect::from_min_size(pos, egui::vec2(cw, ch)), 0., bg);
                }
                if !cell.contents().is_empty() {
                    painter.text(
                        pos,
                        egui::Align2::LEFT_TOP,
                        cell.contents(),
                        font.clone(),
                        fg,
                    );
                }
            }
        }
        if res.has_focus()
            && !screen.hide_cursor()
            && screen.scrollback() == 0
            && self.input.is_some()
        {
            let (r, c) = screen.cursor_position();
            painter.rect_filled(
                egui::Rect::from_min_size(at(r, c), egui::vec2(2., ch)),
                0.,
                theme::TERMINAL_CURSOR,
            );
        }
    }
}
fn key(event: Event, eol: &str) -> Option<Vec<u8>> {
    Some(match event {
        Event::Text(t) | Event::Paste(t) => t.into_bytes(),
        #[cfg(not(target_os = "macos"))]
        Event::Copy => vec![3],
        #[cfg(not(target_os = "macos"))]
        Event::Cut => vec![24],
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            if modifiers.ctrl
                && !modifiers.alt
                && key.name().len() == 1
                && key.name().as_bytes()[0].is_ascii_alphabetic()
            {
                return Some(vec![key.name().as_bytes()[0] & 31]);
            }
            match key {
                Key::Enter => eol,
                Key::Escape => "\x1b",
                Key::Backspace => "\x7f",
                Key::Tab => "\t",
                Key::Delete => "\x1b[3~",
                Key::ArrowUp => "\x1b[A",
                Key::ArrowDown => "\x1b[B",
                Key::ArrowRight => "\x1b[C",
                Key::ArrowLeft => "\x1b[D",
                Key::Home => "\x1b[H",
                Key::End => "\x1b[F",
                _ => return None,
            }
            .as_bytes()
            .to_vec()
        }
        _ => return None,
    })
}
fn color(c: Color, fallback: C) -> C {
    match c {
        Color::Default => fallback,
        Color::Rgb(r, g, b) => C::from_rgb(r, g, b),
        Color::Idx(i @ 0..=15) => {
            let v = [
                0x171d25, 0xe96565, 0x75d59c, 0xf1c971, 0x64adff, 0xd593fc, 0x67d9de, 0xd9e0eb,
                0x8995a6, 0xff8585, 0x88efac, 0xffda84, 0x95c9ff, 0xeeb6ff, 0x9dece7, 0xffffff,
            ][i as usize] as u32;
            C::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
        Color::Idx(i @ 16..=231) => {
            let v = i - 16;
            let f = |k| [0, 95, 135, 175, 215, 255][k as usize];
            C::from_rgb(f(v / 36), f(v / 6 % 6), f(v % 6))
        }
        Color::Idx(i) => C::from_gray(8 + 10 * (i - 232)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_characters() {
        let mut ctrl = egui::Modifiers::CTRL;
        let event = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        assert_eq!(
            key(event(Key::ArrowUp, egui::Modifiers::NONE), "\r").unwrap(),
            b"\x1b[A"
        );
        assert_eq!(
            key(event(Key::Enter, egui::Modifiers::NONE), "\r\n").unwrap(),
            b"\r\n"
        );
        assert_eq!(key(event(Key::C, ctrl), "\r").unwrap(), vec![3]);
        #[cfg(not(target_os = "macos"))]
        assert_eq!(key(Event::Copy, "\r").unwrap(), vec![3]);
        ctrl.alt = true;
        assert_eq!(key(event(Key::Q, ctrl), "\r"), None);
    }
    #[test]
    fn ansi_palette() {
        assert_eq!(color(Color::Idx(231), FG), C::WHITE);
        assert_eq!(color(Color::Rgb(4, 5, 6), FG), C::from_rgb(4, 5, 6));
    }
}
