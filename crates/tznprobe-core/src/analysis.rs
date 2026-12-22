//! Literal markers only. A description cannot run commands or authorize writes.
use crate::history::{Chunk, History};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

pub const EXAMPLE: &str = r#"schema = 1
name = "linux-board"
probe = "bench"
uart = 0
baud = 115200
role = "system console"
wiring = "UART A"
# Informational only. Set these if your board has the corresponding fixture.
reset_connected = false
power_button_connected = false
boot = ["U-Boot 20"]
stages = ["Starting kernel", "Linux version"]
ready = ["login:"]
faults = ["Kernel panic", "Oops:", "watchdog"]
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub schema: u8,
    pub name: String,
    pub probe: String,
    pub uart: u8,
    pub baud: u32,
    pub role: String,
    #[serde(default)]
    pub wiring: String,
    #[serde(default)]
    pub reset_connected: bool,
    #[serde(default)]
    pub power_button_connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supply_connected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_connected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<crate::control::Recipe>,
    pub boot: Vec<String>,
    #[serde(default)]
    pub stages: Vec<String>,
    pub ready: Vec<String>,
    pub faults: Vec<String>,
}
impl Target {
    pub fn parse(s: &str) -> Result<Self> {
        ensure!(s.len() <= 32768, "description exceeds 32 KiB");
        let t: Self = toml::from_str(s).context("invalid target TOML")?;
        ensure!(
            matches!(t.schema, 1 | 2)
                && crate::valid_name(&t.name)
                && crate::valid_name(&t.probe)
                && t.uart < 2,
            "invalid target identity"
        );
        ensure!(
            t.schema == 2
                || (t.supply_connected.is_none()
                    && t.recovery_connected.is_none()
                    && t.recovery.is_none()),
            "supply and recovery settings require schema 2"
        );
        if let Some(recipe) = t.recovery {
            recipe.validate(
                t.supply_connected == Some(true),
                t.recovery_connected == Some(true),
                t.reset_connected,
            )?;
        }
        crate::Line::parse(t.baud, "8N1")?;
        ensure!(
            !t.role.is_empty() && t.role.len() <= 128 && t.wiring.len() <= 512,
            "invalid role or wiring"
        );
        ensure!(
            !t.boot.is_empty() && !t.ready.is_empty(),
            "boot and ready markers required"
        );
        let mut seen = std::collections::HashSet::new();
        for (_, pattern) in t.patterns() {
            ensure!(
                pattern.trim().len() >= 4
                    && pattern.len() <= 256
                    && seen.insert(pattern)
                    && seen.len() <= 32,
                "expected at most 32 distinct markers of 4..256 bytes"
            );
        }
        Ok(t)
    }
    pub fn load(path: &Path) -> Result<Self> {
        ensure!(
            path.symlink_metadata()?.is_file(),
            "expected a regular target file"
        );
        let f = std::fs::File::open(path)?;
        ensure!(f.metadata()?.is_file(), "target must be a file");
        let mut s = String::new();
        f.take(32769).read_to_string(&mut s)?;
        Self::parse(&s)
    }
    pub fn save(&self) -> Result<()> {
        use std::io::Write;
        let file = target_file(&self.name)?;
        let data = toml::to_string(self)?;
        Self::parse(&data)?;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file)
            .context("choose a new target name or remove the previous description first")?;
        f.write_all(data.as_bytes())?;
        f.sync_all()?;
        Ok(())
    }
    pub fn named(name: &str) -> Result<Self> {
        let t = Self::load(&target_file(name)?)?;
        ensure!(t.name == name, "target name mismatch");
        Ok(t)
    }
    pub fn list() -> Result<Vec<String>> {
        let mut names = vec![];
        for item in folder()?.read_dir()? {
            let entry = item?;
            if entry.file_type()?.is_file()
                && let Some(name) = entry
                    .file_name()
                    .to_str()
                    .and_then(|n| n.strip_suffix(".toml"))
                && crate::valid_name(name)
            {
                names.push(name.to_string());
            }
        }
        names.sort();
        Ok(names)
    }
    pub fn remove(name: &str) -> Result<()> {
        Ok(std::fs::remove_file(target_file(name)?)?)
    }
    fn patterns(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("boot", &self.boot),
            ("stage", &self.stages),
            ("ready", &self.ready),
            ("fault", &self.faults),
        ]
        .into_iter()
        .flat_map(|(kind, markers)| markers.iter().map(move |m| (kind, m.as_str())))
    }
}
fn folder() -> Result<std::path::PathBuf> {
    let dir = crate::home()?.join(".targets");
    crate::private(&dir)?;
    Ok(dir)
}
fn target_file(name: &str) -> Result<std::path::PathBuf> {
    ensure!(crate::valid_name(name), "invalid target name");
    Ok(folder()?.join(format!("{name}.toml")))
}

#[derive(Debug, Serialize, Clone)]
pub struct Event {
    pub kind: &'static str,
    pub marker: String,
    pub first: i64,
    pub last: i64,
    pub at_us: i64,
    pub boot: usize,
}
#[derive(Debug, Serialize, Default)]
pub struct Boot {
    pub first: i64,
    pub ready_us: Option<i64>,
    pub elapsed_ms: Option<i64>,
    pub faults: usize,
    pub stages: Vec<String>,
    pub interrupted: bool,
}
#[derive(Debug, Serialize, Default)]
pub struct Report {
    pub recording: String,
    pub target: String,
    pub uart: u8,
    pub incomplete: bool,
    pub clock_changed: bool,
    pub cursor: i64,
    pub next_skip: usize,
    pub more: bool,
    pub events: Vec<Event>,
    pub boots: Vec<Boot>,
}
struct Scan<'a> {
    target: &'a Target,
    report: Report,
    suffix: Vec<u8>,
    sources: Vec<i64>,
    generation: Option<i64>,
    start: Option<i64>,
    previous: Option<i64>,
    overlap: usize,
    limit: usize,
    skip: usize,
}
impl<'a> Scan<'a> {
    fn new(target: &'a Target, id: &str) -> Self {
        let overlap = target.patterns().map(|(_, p)| p.len()).max().unwrap_or(1) - 1;
        Self {
            target,
            overlap,
            limit: 256,
            skip: 0,
            report: Report {
                recording: id.to_string(),
                target: target.name.clone(),
                uart: target.uart,
                ..Default::default()
            },
            suffix: vec![],
            sources: vec![],
            generation: None,
            start: None,
            previous: None,
        }
    }
    fn feed(&mut self, c: Chunk) {
        let r = &mut self.report;
        let backwards = self.previous.is_some_and(|t| c.received_us < t);
        r.clock_changed |= backwards;
        if backwards || c.dropped > 0 || self.generation.is_some_and(|g| g != c.generation) {
            self.suffix.clear();
            self.sources.clear();
            self.start = None;
            r.incomplete = true;
            if let Some(boot) = r.boots.last_mut()
                && boot.ready_us.is_none()
            {
                boot.interrupted = true;
            }
        }
        self.previous = Some(c.received_us);
        self.generation = Some(c.generation);
        let offset = self.suffix.len();
        self.suffix.extend_from_slice(&c.data);
        let mut hits = Vec::new();
        for (kind, m) in self.target.patterns() {
            for i in memchr::memmem::find_iter(&self.suffix, m.as_bytes())
                .filter(|i| i + m.len() > offset)
                .take(self.limit + self.skip + 1)
            {
                hits.push((i, kind, m));
            }
        }
        hits.sort_by_key(|h| h.0);
        let skip = std::mem::take(&mut self.skip);
        for (index, (i, kind, m)) in hits.into_iter().enumerate().skip(skip) {
            if r.events.len() >= self.limit {
                r.incomplete = true;
                r.more = true;
                r.next_skip = index;
                return;
            }
            let first = self.sources.get(i).copied().unwrap_or(c.sequence);
            if kind == "boot" {
                r.boots.push(Boot {
                    first,
                    ..Default::default()
                });
                self.start = Some(c.received_us);
            }
            let boot_index = if self.start.is_some() {
                r.boots.len()
            } else {
                0
            };
            if let (Some(start), Some(b)) = (self.start, r.boots.last_mut()) {
                match kind {
                    "fault" => b.faults += 1,
                    "stage" => b.stages.push(m.into()),
                    "ready" if b.ready_us.is_none() => {
                        b.ready_us = Some(c.received_us);
                        b.elapsed_ms = Some(c.received_us.saturating_sub(start) / 1000);
                    }
                    _ => {}
                }
            }
            r.events.push(Event {
                kind,
                marker: m.into(),
                first,
                last: c.sequence,
                at_us: c.received_us,
                boot: boot_index,
            });
        }
        let drop = self.suffix.len().saturating_sub(self.overlap);
        self.suffix.drain(..drop);
        self.sources.drain(..drop.min(offset));
        self.sources.resize(self.suffix.len(), c.sequence);
        r.cursor = c.sequence;
    }
}

pub fn analyze(
    h: &History,
    target: &Target,
    id: &str,
    after: i64,
    wait: Duration,
) -> Result<Report> {
    page(h, target, id, after, wait, 0, 256)
}

pub fn page(
    h: &History,
    target: &Target,
    id: &str,
    after: i64,
    wait: Duration,
    skip: usize,
    limit: usize,
) -> Result<Report> {
    ensure!(
        (1..=256).contains(&limit) && skip <= 131072,
        "invalid event page"
    );
    ensure!(
        after >= 0 && wait <= Duration::from_secs(300),
        "invalid cursor or timeout"
    );
    let rec = h.recording(id)?;
    ensure!(
        target.probe == rec.probe && target.uart == rec.uart,
        "target does not match recording"
    );
    let mut scan = Scan::new(target, id);
    scan.limit = limit;
    scan.skip = skip;
    for c in h.prefix(id, after, scan.overlap)? {
        if c.dropped > 0 || scan.generation.is_some_and(|g| g != c.generation) {
            scan.suffix.clear();
            scan.sources.clear();
        }
        scan.generation = Some(c.generation);
        scan.previous = Some(c.received_us);
        scan.suffix.extend_from_slice(&c.data);
        scan.sources.resize(scan.suffix.len(), c.sequence);
    }
    scan.report.incomplete = rec.truncated || after > 0 || skip > 0;
    scan.report.cursor = after;
    let deadline = Instant::now() + wait;
    let mut end = h.latest_sequence(id)?;
    let mut total = 0;
    let mut count = 0;
    loop {
        let prior = scan.report.cursor;
        let rows = h.read(id, scan.report.cursor, 32)?;
        for row in rows {
            if row.sequence > end {
                break;
            }
            total += row.data.len();
            count += 1;
            scan.feed(row);
            if total >= 8 * 1024 * 1024
                || count >= 32768
                || scan.report.events.len() >= limit
                || scan.report.more
            {
                scan.report.more |= scan.report.cursor < end;
                scan.report.incomplete |= scan.report.more;
                return Ok(scan.report);
            }
        }
        if scan.report.cursor < end {
            ensure!(
                scan.report.cursor > prior,
                "recording changed during analysis"
            );
            if !wait.is_zero() && Instant::now() >= deadline {
                scan.report.incomplete = true;
                scan.report.more = true;
                return Ok(scan.report);
            }
            continue;
        }
        if !scan.report.events.is_empty() || wait.is_zero() || Instant::now() >= deadline {
            return Ok(scan.report);
        }
        std::thread::sleep(Duration::from_millis(100));
        end = h.latest_sequence(id)?;
    }
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub ready_delta_ms: Option<i64>,
    pub new_faults: Vec<String>,
    pub missing_stages: Vec<String>,
    pub incomplete: bool,
}
pub fn compare(before: &Report, after: &Report) -> Comparison {
    let last = |r: &Report| r.boots.last().and_then(|b| b.elapsed_ms);
    let difference = |a: &Report, b: &Report, kind: &str| {
        a.events
            .iter()
            .filter(|e| {
                e.boot == a.boots.len()
                    && e.kind == kind
                    && !b
                        .events
                        .iter()
                        .any(|x| x.boot == b.boots.len() && x.kind == kind && x.marker == e.marker)
            })
            .map(|e| e.marker.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    Comparison {
        ready_delta_ms: last(after).zip(last(before)).map(|(a, b)| a - b),
        new_faults: difference(after, before, "fault"),
        missing_stages: difference(before, after, "stage"),
        incomplete: before.incomplete || after.incomplete,
    }
}

#[derive(Serialize)]
pub struct Pair {
    pub index_a: usize,
    pub index_b: usize,
    pub first_a: i64,
    pub first_b: i64,
    pub delta_us: i64,
}
#[derive(Serialize)]
pub struct Correlation {
    pub recording_a: String,
    pub recording_b: String,
    pub nearby: Vec<Pair>,
    pub incomplete: bool,
}
/// Match by host receive timestamps. Proximity cannot establish causality.
pub fn correlate(a: &Report, b: &Report, window_ms: u64) -> Result<Correlation> {
    ensure!(a.uart != b.uart, "select recordings from different UARTs");
    ensure!(
        (1..=60000).contains(&window_ms),
        "expected window of 1..60000 ms"
    );
    ensure!(
        !a.clock_changed && !b.clock_changed,
        "clock stepped during capture"
    );
    let mut nearby = Vec::new();
    let mut incomplete = a.incomplete || b.incomplete;
    'outer: for (index_a, x) in a.events.iter().enumerate() {
        for (index_b, y) in b.events.iter().enumerate() {
            let delta_us = y.at_us.saturating_sub(x.at_us);
            if delta_us.unsigned_abs() <= window_ms * 1000 {
                if nearby.len() >= 256 {
                    incomplete = true;
                    break 'outer;
                }
                nearby.push(Pair {
                    index_a,
                    index_b,
                    first_a: x.first,
                    first_b: y.first,
                    delta_us,
                });
            }
        }
    }
    Ok(Correlation {
        recording_a: a.recording.clone(),
        recording_b: b.recording.clone(),
        nearby,
        incomplete,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block(n: i64, data: &[u8]) -> Chunk {
        Chunk {
            sequence: n,
            session: "a".into(),
            received_us: n * 1000,
            generation: 0,
            dropped: 0,
            data: data.to_vec(),
        }
    }
    #[test]
    fn split_markers_gaps_and_clock_steps() {
        let t = Target::parse(EXAMPLE).unwrap();
        let mut s = Scan::new(&t, "a");
        for (n, bytes) in [
            b"U-".as_slice(),
            b"Boo",
            b"t 2026 Starting kernel",
            b"login: Kernel panic U-Boot 2026 log",
        ]
        .into_iter()
        .enumerate()
        {
            s.feed(block(n as i64 + 1, bytes));
        }
        let mut gap = block(5, b"in:");
        gap.dropped = 9;
        s.feed(gap);
        let mut step = block(6, b"login:");
        step.received_us = 0;
        s.feed(step);
        let r = s.report;
        assert_eq!((r.events[0].first, r.events[0].last), (1, 3));
        assert_eq!(r.boots.len(), 2);
        assert_eq!(r.boots[0].elapsed_ms, Some(1));
        assert_eq!(r.boots[0].faults, 1);
        assert!(r.boots[1].ready_us.is_none() && r.incomplete && r.clock_changed);
    }
    #[test]
    fn dense_page_keeps_a_cursor_inside_one_chunk() {
        let t = Target::parse(EXAMPLE).unwrap();
        let input = b"Oops:".repeat(320);
        let mut s = Scan::new(&t, "a");
        s.feed(block(1, &input));
        assert_eq!(
            (s.report.cursor, s.report.next_skip, s.report.events.len()),
            (0, 256, 256)
        );
        let mut next = Scan::new(&t, "a");
        next.skip = s.report.next_skip;
        next.feed(block(1, &input));
        assert_eq!((next.report.cursor, next.report.events.len()), (1, 64));
    }
    #[test]
    fn reject_commands_and_duplicate_patterns() {
        assert!(Target::parse(&format!("{EXAMPLE}command='ignored'")).is_err());
        assert!(Target::parse(&EXAMPLE.replace("Kernel panic", "login:")).is_err());
    }
}

#[cfg(test)]
mod fixture_tests {
    use super::*;

    #[test]
    fn recovery_requires_explicit_hardware_and_schema() {
        let recipe = "\n[recovery]\nmethod = \"cold_boot\"\ndischarge_ms = 1000\nsetup_ms = 100\nsample_ms = 3000\n";
        assert!(Target::parse(&format!("{EXAMPLE}{recipe}")).is_err());
        let v2 = EXAMPLE.replace("schema = 1", "schema = 2");
        assert!(Target::parse(&format!("{v2}{recipe}")).is_err());
        let wired = format!("{v2}\nsupply_connected = true\nrecovery_connected = true\n{recipe}");
        assert!(Target::parse(&wired).is_ok());
        assert!(Target::parse(&wired.replace("3000", "60001")).is_err());
        assert!(Target::parse(&wired.replace("cold_boot", "reset")).is_err());
    }
}
