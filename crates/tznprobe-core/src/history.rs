//! Private receive history. SQLite work belongs on a background worker.
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const WEEK_US: i64 = 7 * 24 * 3600 * 1_000_000;
const LIMIT: i64 = 1 << 30;
const MAX_CHUNK: usize = 16384;

#[derive(Debug, serde::Serialize)]
pub struct Recording {
    pub id: String,
    pub probe: String,
    pub uart: u8,
    pub transport: String,
    pub started: i64,
    pub ended: Option<i64>,
    pub pinned: bool,
    pub truncated: bool,
    pub paused: bool,
}
pub struct History {
    db: Connection,
    limit: i64,
}

#[derive(Debug, serde::Serialize)]
pub struct Chunk {
    pub sequence: i64,
    pub session: String,
    pub received_us: i64,
    pub generation: i64,
    pub dropped: i64,
    pub data: Vec<u8>,
}

pub fn now_us() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as i64
}

impl History {
    pub fn open() -> Result<Self> {
        let path = crate::home()?.join(".history");
        crate::private(&path)?;
        let mut store = Self::init(Connection::open(path.join("rx-v1.sqlite"))?, LIMIT)?;
        let now = now_us();
        if store.db.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE pinned=0 AND coalesce(ended,heartbeat,started)<?) OR EXISTS(SELECT 1 FROM chunks JOIN sessions ON session=id WHERE pinned=0 AND received<?)",params![now-WEEK_US,now-WEEK_US],|r|r.get::<_,bool>(0))? {
            store.prune(now)?;
        }
        Ok(store)
    }
    fn init(db: Connection, limit: i64) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(2))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
          PRAGMA synchronous=NORMAL;
          PRAGMA foreign_keys=ON;
          PRAGMA secure_delete=ON;
          CREATE TABLE IF NOT EXISTS sessions(
            id TEXT PRIMARY KEY, probe TEXT NOT NULL, uart INTEGER NOT NULL,
            transport TEXT NOT NULL, started INTEGER NOT NULL,heartbeat INTEGER,ended INTEGER,generation INTEGER NOT NULL DEFAULT 0,resume_us INTEGER NOT NULL DEFAULT 0, paused INTEGER NOT NULL DEFAULT 0,
            pinned INTEGER NOT NULL DEFAULT 0, truncated INTEGER NOT NULL DEFAULT 0);
          CREATE TABLE IF NOT EXISTS chunks(
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            received INTEGER NOT NULL, generation INTEGER NOT NULL,lost INTEGER NOT NULL, payload BLOB NOT NULL);
          CREATE INDEX IF NOT EXISTS stream ON chunks(session,seq);
          CREATE INDEX IF NOT EXISTS age ON chunks(received);
          CREATE TABLE IF NOT EXISTS usage(total INTEGER NOT NULL);
          INSERT INTO usage SELECT 0 WHERE NOT EXISTS(SELECT 1 FROM usage);
          CREATE TRIGGER IF NOT EXISTS added AFTER INSERT ON chunks
          WHEN (SELECT pinned FROM sessions WHERE id=new.session)=0 BEGIN
            UPDATE usage SET total=total+length(new.payload)+128;
          END;
          CREATE TRIGGER IF NOT EXISTS removed BEFORE DELETE ON chunks
          WHEN (SELECT pinned FROM sessions WHERE id=old.session)=0 BEGIN
            UPDATE usage SET total=total-length(old.payload)-128;
          END;",
        )?;
        Ok(Self { db, limit })
    }

    pub fn list(&self) -> Result<Vec<Recording>> {
        self.recordings(None)
    }
    pub fn recording(&self, id: &str) -> Result<Recording> {
        self.recordings(Some(id))?
            .pop()
            .ok_or_else(|| anyhow::anyhow!("unknown recording"))
    }
    fn recordings(&self, id: Option<&str>) -> Result<Vec<Recording>> {
        let mut q=self.db.prepare("SELECT id,probe,uart,transport,started,ended,pinned,truncated,paused FROM sessions WHERE ?1 IS NULL OR id=?1 ORDER BY started DESC LIMIT 500")?;
        Ok(q.query_map([id], |row| {
            Ok(Recording {
                id: row.get(0)?,
                probe: row.get(1)?,
                uart: row.get(2)?,
                transport: row.get(3)?,
                started: row.get(4)?,
                ended: row.get(5)?,
                pinned: row.get(6)?,
                truncated: row.get(7)?,
                paused: row.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }
    pub(crate) fn heartbeat(&self, id: &str) -> Result<()> {
        self.db.execute(
            "UPDATE sessions SET heartbeat=? WHERE id=?",
            params![now_us(), id],
        )?;
        Ok(())
    }
    pub(crate) fn finish(&self, id: &str) -> Result<()> {
        self.db.execute(
            "UPDATE sessions SET ended=? WHERE id=?",
            params![now_us(), id],
        )?;
        Ok(())
    }
    pub fn pause(&self, id: &str, paused: bool) -> Result<()> {
        // Discard queued data received before resume, even if the writer was delayed.
        ensure!(self.db.execute("UPDATE sessions SET paused=?, generation=generation+1, truncated=1, resume_us=? WHERE id=? AND ended IS NULL",params![paused,now_us(),id])?==1,"unknown or ended session");
        Ok(())
    }

    pub fn start(&self, id: &str, probe: &str, uart: u8, transport: &str) -> Result<()> {
        ensure!(
            uart < 2
                && crate::valid_name(probe)
                && crate::valid_name(id)
                && matches!(transport, "usb" | "wifi"),
            "invalid recording identity"
        );
        self.db.execute(
            "INSERT INTO sessions(id,probe,uart,transport,started) VALUES(?,?,?,?,?)",
            params![id, probe, uart, transport, now_us()],
        )?;
        Ok(())
    }

    pub fn append(&mut self, id: &str, received: i64, lost: u64, data: &[u8]) -> Result<()> {
        ensure!(
            data.len() <= MAX_CHUNK && (!data.is_empty() || lost > 0),
            "invalid chunk"
        );
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO chunks(session,received,lost,payload,generation) SELECT id,?,?,?,generation FROM sessions WHERE id=? AND paused=0 AND resume_us<=?",
            params![received, i64::try_from(lost)?, data,id,received],
        )?;
        Self::trim(&tx, self.limit)?;
        tx.commit()?;
        Ok(())
    }

    fn trim(db: &Connection, limit: i64) -> Result<()> {
        while db.query_row("SELECT total FROM usage", [], |r| r.get::<_, i64>(0))? > limit {
            let seq = db.query_row(
                "SELECT seq FROM chunks c JOIN sessions s ON c.session=s.id
                WHERE s.pinned=0 ORDER BY seq LIMIT 1",
                [],
                |r| r.get::<_, i64>(0),
            )?;
            db.execute(
                "UPDATE sessions SET truncated=1 WHERE id=(SELECT session FROM chunks WHERE seq=?)",
                [seq],
            )?;
            db.execute("DELETE FROM chunks WHERE seq=?", [seq])?;
        }
        Ok(())
    }

    pub fn prune(&mut self, now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        let cutoff = now.saturating_sub(WEEK_US);
        tx.execute(
            "UPDATE sessions SET truncated=1 WHERE pinned=0 AND id IN
          (SELECT session FROM chunks WHERE received<?)",
            [cutoff],
        )?;
        tx.execute(
            "DELETE FROM chunks WHERE received<? AND session IN
          (SELECT id FROM sessions WHERE pinned=0)",
            [cutoff],
        )?;
        tx.execute("DELETE FROM sessions WHERE pinned=0 AND coalesce(ended,heartbeat,started)<? AND NOT EXISTS(SELECT 1 FROM chunks WHERE session=sessions.id)",[cutoff])?;
        Self::trim(&tx, self.limit)?;
        tx.commit()?;
        Ok(())
    }

    pub fn pin(&mut self, id: &str, pinned: bool) -> Result<()> {
        let tx = self.db.transaction()?;
        ensure!(
            tx.execute(
                "UPDATE sessions SET pinned=? WHERE id=?",
                params![pinned, id]
            )? == 1,
            "unknown session"
        );
        tx.execute(
            "UPDATE usage SET total=(SELECT coalesce(sum(length(payload)+128),0)
          FROM chunks JOIN sessions ON session=id WHERE pinned=0)",
            [],
        )?;
        Self::trim(&tx, self.limit)?;
        tx.commit()?;
        self.prune(now_us())
    }

    pub fn delete(&mut self, id: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM chunks WHERE session=?", [id])?;
        ensure!(
            tx.execute("DELETE FROM sessions WHERE id=?", [id])? == 1,
            "unknown session"
        );
        tx.commit()?;
        self.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
        Ok(())
    }

    /// Return a cursor immediately before the newest N blocks.
    pub fn tail_cursor(&self, id: &str, n: usize) -> Result<i64> {
        ensure!((1..=256).contains(&n), "invalid tail size");
        Ok(self.db.query_row("SELECT coalesce((SELECT seq FROM chunks WHERE session=? ORDER BY seq DESC LIMIT 1 OFFSET ?),0)",params![id,n as i64], |r| r.get(0))?)
    }

    pub fn latest_sequence(&self, id: &str) -> Result<i64> {
        Ok(self.db.query_row("SELECT coalesce((SELECT seq FROM chunks WHERE session=?1 ORDER BY seq DESC LIMIT 1),0) FROM sessions WHERE id=?1",[id],|r|r.get(0))?)
    }
    pub fn extent(&self, id: &str) -> Result<(i64, i64, bool)> {
        Ok(self.db.query_row("SELECT coalesce(max(seq),0),count(seq),truncated FROM sessions LEFT JOIN chunks ON session=id WHERE id=? GROUP BY id",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?)
    }

    pub fn exists(&self, id: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?)",
            [id],
            |r| r.get(0),
        )?)
    }

    /// A bounded lookbehind for a marker split at the requested cursor.
    pub(crate) fn prefix(&self, id: &str, after: i64, max: usize) -> Result<Vec<Chunk>> {
        let mut q = self.db.prepare(
            "SELECT seq,received,generation,lost,payload FROM chunks
            WHERE session=? AND seq<=? ORDER BY seq DESC LIMIT 256",
        )?;
        let mut rows = q.query(params![id, after])?;
        let mut out = Vec::new();
        let mut remaining = max;
        while remaining > 0
            && let Some(r) = rows.next()?
        {
            let bytes: Vec<u8> = r.get(4)?;
            let data = bytes[bytes.len().saturating_sub(remaining)..].to_vec();
            remaining -= data.len();
            out.push(Chunk {
                session: id.into(),
                sequence: r.get(0)?,
                received_us: r.get(1)?,
                generation: r.get(2)?,
                dropped: r.get(3)?,
                data,
            });
        }
        out.reverse();
        Ok(out)
    }
    pub fn read(&self, id: &str, after: i64, count: usize) -> Result<Vec<Chunk>> {
        ensure!(
            after >= 0 && (1..=256).contains(&count),
            "invalid history range"
        );
        let mut q = self.db.prepare(
            "SELECT seq,session,received,lost,payload,generation FROM chunks
           WHERE session=? AND seq>? ORDER BY seq LIMIT ?",
        )?;
        let rows = q.query_map(params![id, after, count as i64], |r| {
            Ok(Chunk {
                sequence: r.get(0)?,
                session: r.get(1)?,
                received_us: r.get(2)?,
                dropped: r.get(3)?,
                data: r.get(4)?,
                generation: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_metadata_expires_but_live_idle_session_survives() -> Result<()> {
        let mut h = History::init(Connection::open_in_memory()?, LIMIT)?;
        h.start("live", "bench", 0, "usb")?;
        h.start("dead", "bench", 1, "usb")?;
        h.db.execute("UPDATE sessions SET started=0", [])?;
        h.heartbeat("live")?;
        h.prune(now_us())?;
        assert!(h.exists("live")? && !h.exists("dead")?);
        Ok(())
    }
    #[test]
    fn pause_excludes_queued_data() -> Result<()> {
        let mut h = History::init(Connection::open_in_memory()?, LIMIT)?;
        h.start("a", "bench", 0, "usb")?;
        h.pause("a", true)?;
        h.append("a", now_us(), 0, b"secret")?;
        h.pause("a", false)?;
        h.append("a", 1, 0, b"stale")?;
        h.append("a", now_us(), 0, b"public")?;
        h.finish("a")?;
        assert!(h.pause("a", true).is_err());
        assert!(h.list()?[0].truncated);
        let rows = h.read("a", 0, 10)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(h.extent("a")?, (rows[0].sequence, 1, true));
        assert_eq!(rows[0].data, b"public");
        Ok(())
    }
    #[test]
    fn retention_across_uarts_and_pins() -> Result<()> {
        let mut h = History::init(Connection::open_in_memory()?, 260)?;
        let now = now_us();
        for i in 0..2 {
            h.start(&i.to_string(), "bench", i, "wifi")?;
        }
        h.append("0", now, 0, &[0, 255])?;
        h.pin("0", true)?;
        h.append("1", now, 0, b"ab")?;
        h.append("1", now + 1, 0, b"cd")?;
        h.append("1", now + 2, 4, b"ef")?;
        let cursor = h.tail_cursor("1", 1)?;
        assert_eq!(h.read("1", cursor, 8)?[0].data, b"ef");
        let rows = h.read("1", 0, 8)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].data, b"cd");
        assert_eq!(h.read("1", rows[0].sequence, 1)?[0].dropped, 4);
        h.prune(now + WEEK_US + 3)?;
        assert!(h.read("1", 0, 1)?.is_empty());
        assert_eq!(h.read("0", 0, 1)?[0].data, [0, 255]);
        h.delete("0")?;
        assert!(h.read("0", 0, 1)?.is_empty());
        Ok(())
    }
}
