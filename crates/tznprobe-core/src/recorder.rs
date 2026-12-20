//! Receive-only tap. A full queue drops history, never forwarded bytes.
use crate::history::{History, now_us};
use anyhow::Result;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn recording_failed() -> bool {
    FAILED.swap(false, Ordering::Relaxed)
}
fn failure(e: anyhow::Error) {
    FAILED.store(true, Ordering::Relaxed);
    eprintln!("Recording stopped: {e}");
}

struct Block {
    at: i64,
    skipped: u64,
    bytes: Vec<u8>,
}
pub(crate) struct Recorder {
    pub id: String,
    tx: Option<SyncSender<Block>>,
    lost: Arc<AtomicU64>,
    done: Receiver<()>,
}

impl Recorder {
    pub fn start(probe: String, uart: u8, via: &'static str) -> Option<Self> {
        match Self::spawn(probe, uart, via) {
            Ok(r) => Some(r),
            Err(e) => {
                failure(e);
                None
            }
        }
    }
    fn spawn(probe: String, uart: u8, via: &'static str) -> Result<Self> {
        let mut nonce = [0; 16];
        openssl::rand::rand_bytes(&mut nonce)?;
        let id = format!("{:032x}", u128::from_be_bytes(nonce));
        let (tx, rx) = mpsc::sync_channel(128);
        let (finish, done) = mpsc::channel();
        let lost = Arc::new(AtomicU64::new(0));
        let tail = lost.clone();
        let recording_id = id.clone();
        std::thread::Builder::new()
            .name("rx-history".into())
            .spawn(move || {
                let run = || -> Result<()> {
                    let mut history = History::open()?;
                    history.start(&id, &probe, uart, via)?;
                    drain(&mut history, &id, rx, &tail)
                };
                if let Err(e) = run() {
                    failure(e);
                }
                let _ = finish.send(());
            })?;
        Ok(Self {
            id: recording_id,
            tx: Some(tx),
            lost,
            done,
        })
    }
    pub fn receive(&mut self, data: &[u8]) {
        let Some(tx) = &self.tx else {
            return;
        };
        for bytes in data.chunks(16384) {
            let skipped = self.lost.swap(0, Ordering::Relaxed);
            let block = Block {
                at: now_us(),
                skipped,
                bytes: bytes.to_vec(),
            };
            if let Err(e) = tx.try_send(block) {
                self.lost
                    .fetch_add(skipped + bytes.len() as u64, Ordering::Relaxed);
                if matches!(e, mpsc::TrySendError::Disconnected(_)) {
                    self.tx = None;
                    break;
                }
            }
        }
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.tx.take();
        if self.done.recv_timeout(Duration::from_secs(3)).is_err() {
            eprintln!("Recording shutdown unconfirmed");
        }
    }
}

fn drain(h: &mut History, id: &str, rx: Receiver<Block>, tail: &AtomicU64) -> Result<()> {
    let mut sweep = Instant::now();
    let mut missing = 0u64;
    loop {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(b) => {
                let lost = missing + b.skipped;
                match h.append(id, b.at, lost, &b.bytes) {
                    Ok(()) => missing = 0,
                    Err(e) if busy(&e) => missing = lost + b.bytes.len() as u64,
                    Err(e) => return Err(e),
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                let n = missing + tail.load(Ordering::Relaxed);
                if n > 0 {
                    h.append(id, now_us(), n, &[])?;
                }
                return h.finish(id);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if sweep.elapsed() >= Duration::from_secs(60) {
            if let Err(e) = h.heartbeat(id).and_then(|_| h.prune(now_us()))
                && !busy(&e)
            {
                return Err(e);
            }
            sweep = Instant::now();
        }
    }
}

fn busy(e: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    matches!(
        e.downcast_ref::<rusqlite::Error>()
            .and_then(|e| e.sqlite_error_code()),
        Some(DatabaseBusy | DatabaseLocked)
    )
}

#[test]
fn queue_reports_loss_without_blocking() {
    let (tx, rx) = mpsc::sync_channel(1);
    let (finish, done) = mpsc::channel();
    let mut r = Recorder {
        id: "fixture".into(),
        tx: Some(tx),
        lost: Arc::default(),
        done,
    };
    r.receive(b"first");
    r.receive(b"skipped");
    assert_eq!(rx.recv().unwrap().bytes, b"first");
    r.receive(b"last");
    assert_eq!(rx.recv().unwrap().skipped, 7);
    finish.send(()).unwrap();
}
