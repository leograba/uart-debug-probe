//! Local approval broker. Controls MCP requests. Shell access under this OS account remains privileged.
use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, params};
use std::time::{Duration, Instant};
use tznprobe_core::history::now_us;

pub fn nonce() -> Result<String> {
    let mut bytes = [0; 16];
    openssl::rand::rand_bytes(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

#[derive(Debug, serde::Serialize)]
pub struct Request {
    pub id: String,
    pub client: String,
    /// The name the agent gave in its handshake. Self-reported, not verified.
    pub agent: String,
    pub scope: String,
    pub action: String,
    pub preview: String,
    pub decision: String,
    pub created: i64,
}

/// Something a connection may repeat without asking, until it expires.
#[derive(Debug, serde::Serialize)]
pub struct Grant {
    pub client: String,
    pub agent: String,
    pub scope: String,
    pub action: String,
    pub until_us: i64,
}

/// Printable ASCII only and at most 48 characters, because the name is shown
/// next to a decision and comes from the agent itself.
pub fn display_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric() || " ._-".contains(*c))
        .take(48)
        .collect::<String>()
        .trim()
        .to_string()
}

pub struct Broker(Connection);
impl Broker {
    pub fn open() -> Result<Self> {
        let dir = tznprobe_core::home()?.join(".agents");
        tznprobe_core::private(&dir)?;
        Self::init(Connection::open(dir.join("permissions.sqlite"))?)
    }
    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(2))?;
        db.execute_batch("PRAGMA secure_delete=ON;
          CREATE TABLE IF NOT EXISTS requests(id TEXT PRIMARY KEY,client TEXT,scope TEXT,action TEXT,preview TEXT,decision TEXT,created INTEGER);
          CREATE TABLE IF NOT EXISTS grants(client TEXT,scope TEXT,action TEXT,until_us INTEGER,PRIMARY KEY(client,scope,action));
          CREATE TABLE IF NOT EXISTS agents(client TEXT PRIMARY KEY,name TEXT,seen INTEGER);")?;
        let now = now_us();
        db.execute("DELETE FROM grants WHERE until_us<=?", [now])?;
        db.execute(
            "UPDATE requests SET decision='expired',preview='' WHERE decision='ask' AND created<?",
            [now - 30_000_000],
        )?;
        db.execute(
            "DELETE FROM requests WHERE created<?",
            [now - 7 * 86_400_000_000],
        )?;
        db.execute(
            "DELETE FROM agents WHERE seen<? AND client NOT IN (SELECT client FROM requests) AND client NOT IN (SELECT client FROM grants)",
            [now - 7 * 86_400_000_000],
        )?;
        Ok(Self(db))
    }
    pub fn list(&self, audit: bool) -> Result<Vec<Request>> {
        let mut q=self.0.prepare("SELECT id,r.client,scope,action,preview,decision,created,COALESCE(name,'') FROM requests r LEFT JOIN agents a ON a.client=r.client WHERE ? OR decision='ask' ORDER BY created DESC LIMIT 100")?;
        Ok(q.query_map([audit], |r| {
            Ok(Request {
                id: r.get(0)?,
                client: r.get(1)?,
                scope: r.get(2)?,
                action: r.get(3)?,
                preview: r.get(4)?,
                decision: r.get(5)?,
                created: r.get(6)?,
                agent: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }
    /// Grants that are in force now, soonest to expire first.
    pub fn grants(&self) -> Result<Vec<Grant>> {
        let mut q = self.0.prepare("SELECT g.client,COALESCE(name,''),scope,action,until_us FROM grants g LEFT JOIN agents a ON a.client=g.client WHERE until_us>? ORDER BY until_us LIMIT 1000")?;
        Ok(q.query_map([now_us()], |r| {
            Ok(Grant {
                client: r.get(0)?,
                agent: r.get(1)?,
                scope: r.get(2)?,
                action: r.get(3)?,
                until_us: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }
    /// Remember what a connection calls itself.
    pub fn name(&self, client: &str, name: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO agents(client,name,seen) VALUES(?,?,?)",
            params![client, display_name(name), now_us()],
        )?;
        Ok(())
    }
    pub fn decide(&mut self, id: &str, choice: &str) -> Result<()> {
        ensure!(
            matches!(choice, "once" | "allow" | "deny"),
            "choose once, allow or deny"
        );
        let tx = self.0.transaction()?;
        let now = now_us();
        ensure!(tx.execute("UPDATE requests SET decision=?,preview='' WHERE id=? AND decision='ask' AND created BETWEEN ? AND ?",params![choice,id,now-30_000_000,now])?==1,"request no longer pending");
        tx.commit()?;
        Ok(())
    }
    pub fn revoke(&mut self, client: &str) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM grants WHERE client=?", [client])?;
        tx.execute("UPDATE requests SET decision='revoked',preview='' WHERE client=? AND decision IN ('ask','once','allow','granted')", [client])?;
        tx.commit()?;
        Ok(())
    }
    fn submit(&self, client: &str, scope: &str, action: &str, preview: &str) -> Result<String> {
        let id = nonce()?;
        let now = now_us();
        self.0.execute("INSERT INTO requests SELECT ?1,?2,?3,?4,CASE WHEN allowed THEN '' ELSE ?5 END,CASE WHEN allowed THEN 'granted' ELSE 'ask' END,?6 FROM (SELECT EXISTS(SELECT 1 FROM grants WHERE client=?2 AND scope=?3 AND action=?4 AND until_us>?6) AS allowed)",params![id,client,scope,action,preview,now])?;
        Ok(id)
    }
    fn take(&self, id: &str) -> Result<bool> {
        let state: String =
            self.0
                .query_row("SELECT decision FROM requests WHERE id=?", [id], |r| {
                    r.get(0)
                })?;
        if state == "ask" {
            return Ok(false);
        }
        let tx = self.0.unchecked_transaction()?;
        let now = now_us();
        ensure!(
            tx.execute(
                "UPDATE requests SET decision='used-'||decision WHERE id=?
            AND decision IN ('once','allow','granted') AND created BETWEEN ? AND ?",
                params![id, now - 30_000_000, now]
            )? == 1,
            "permission denied or expired"
        );
        if state == "allow" {
            tx.execute("INSERT OR REPLACE INTO grants SELECT client,scope,action,? FROM requests WHERE id=?",params![now+3_600_000_000_i64,id])?;
        }
        tx.commit()?;
        Ok(true)
    }

    pub async fn authorize(
        self,
        client: &str,
        scope: &str,
        action: &str,
        preview: &str,
    ) -> Result<()> {
        let id = self.submit(client, scope, action, preview)?;
        let mut pending = Pending(self, id, true);
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            if pending.0.take(&pending.1)? {
                pending.2 = false;
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        bail!("approval timed out, open tznprobe agent permissions")
    }
}

struct Pending(Broker, String, bool);
impl Drop for Pending {
    fn drop(&mut self) {
        if self.2 {
            let _=self.0.0.execute("UPDATE requests SET decision='cancelled',preview='' WHERE id=? AND decision IN ('ask','once','allow','granted')",[&self.1]);
        }
    }
}

#[test]
fn scoped_grants_and_revocation() -> Result<()> {
    let mut b = Broker::init(Connection::open_in_memory()?)?;
    let request = |b: &Broker, c, s, a| b.submit(c, s, a, "demo");
    let id = request(&b, "one", "A", "read")?;
    assert!(!b.take(&id)?);
    b.decide(&id, "allow")?;
    assert!(b.take(&id)? && b.take(&id).is_err());
    for (c, s, a) in [
        ("two", "A", "read"),
        ("one", "B", "read"),
        ("one", "A", "send"),
    ] {
        assert!(!b.take(&request(&b, c, s, a)?)?);
    }
    assert!(b.take(&request(&b, "one", "A", "read")?)?);
    let pending = request(&b, "one", "A", "read")?;
    b.name("one", "Example\u{1b}[31m Agent\n")?;
    let grants = b.grants()?;
    assert_eq!(grants.len(), 1);
    assert_eq!(
        (grants[0].client.as_str(), grants[0].agent.as_str()),
        ("one", "Example31m Agent")
    );
    assert_eq!(
        (grants[0].scope.as_str(), grants[0].action.as_str()),
        ("A", "read")
    );
    assert!(grants[0].until_us > now_us());
    assert!(
        b.list(true)?
            .iter()
            .all(|r| (r.client == "one") == !r.agent.is_empty())
    );
    b.revoke("one")?;
    assert!(b.grants()?.is_empty());
    assert!(b.take(&pending).is_err());
    assert!(!b.take(&request(&b, "one", "A", "read")?)?);
    assert_eq!(display_name(&"x".repeat(80)).len(), 48);
    Ok(())
}
