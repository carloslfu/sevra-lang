use super::{Event, limit};
use crate::{Moment, Result, diagnostic::error};
#[cfg(feature = "sqlite")]
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
#[cfg(feature = "sqlite")]
use std::path::Path;

const MAX_EVENTS: usize = 16_384;
const MAX_EVENT_SIZE: usize = 256 * 1024;
const MAX_TOTAL_SIZE: usize = 32 * 1024 * 1024;

pub(super) struct Journal {
    pub genesis: Moment,
    pub events: Vec<Event>,
    bytes: usize,
    #[cfg(feature = "sqlite")]
    db: Option<Connection>,
}
fn storage(e: impl std::fmt::Display) -> Box<crate::Diagnostic> {
    error(
        "R030",
        "storage",
        e.to_string(),
        "Check the file, format and available storage",
    )
}
impl Journal {
    pub fn memory(genesis: Moment) -> Self {
        Self {
            genesis,
            events: vec![],
            bytes: 0,
            #[cfg(feature = "sqlite")]
            db: None,
        }
    }
    fn check_size(&self, n: usize) -> Result<()> {
        if self.events.len() >= MAX_EVENTS || n > MAX_EVENT_SIZE || self.bytes + n > MAX_TOTAL_SIZE
        {
            return Err(limit());
        }
        Ok(())
    }
    pub fn append(&mut self, event: Event) -> Result<()> {
        let bytes = serde_json::to_string(&event).map_err(storage)?;
        self.check_size(bytes.len())?;
        #[cfg(feature = "sqlite")]
        if let Some(db) = &mut self.db {
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(storage)?;
            let head: i64 = tx
                .query_row("SELECT coalesce(max(seq),0) FROM events", [], |r| r.get(0))
                .map_err(storage)?;
            if head != self.events.len() as i64 {
                return Err(error(
                    "R031",
                    "storage",
                    "Concurrent writer changed the world",
                    "Reopen the snapshot and revalidate before retrying",
                ));
            }
            tx.execute(
                "INSERT INTO events(seq,payload) VALUES (?1,?2)",
                (head + 1, &bytes),
            )
            .map_err(storage)?;
            tx.commit().map_err(storage)?;
        }
        self.bytes += bytes.len();
        self.events.push(event);
        Ok(())
    }
}

#[cfg(feature = "sqlite")]
impl Journal {
    fn connect(path: &Path, read_only: bool) -> Result<Connection> {
        let mode = if read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        };
        let db = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .map_err(storage)?;
        db.busy_timeout(std::time::Duration::from_secs(3))
            .map_err(storage)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;")
            .map_err(storage)?;
        Ok(db)
    }
    pub fn create(path: &Path, source: &str, genesis: Moment) -> Result<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path).map_err(storage)?;
        let mut db = Self::connect(path, false)?;
        let tx = db.transaction().map_err(storage)?;
        tx.execute_batch("CREATE TABLE world (format INTEGER PRIMARY KEY CHECK(format=1), source TEXT NOT NULL, genesis TEXT NOT NULL) STRICT;
                          CREATE TABLE events (seq INTEGER PRIMARY KEY, payload TEXT NOT NULL) STRICT;").map_err(storage)?;
        tx.execute(
            "INSERT INTO world VALUES(1,?1,?2)",
            (source, genesis.to_string()),
        )
        .map_err(storage)?;
        tx.commit().map_err(storage)?;
        Ok(Self {
            db: Some(db),
            ..Self::memory(genesis)
        })
    }
    pub fn open(path: &Path, detach: bool) -> Result<(String, Self)> {
        let mut db = Self::connect(path, detach)?;
        let tx = db.transaction().map_err(storage)?;
        let (source, genesis): (String, String) = tx
            .query_row(
                "SELECT source, genesis FROM world WHERE format=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(storage)?;
        let mut journal = Self::memory(Moment::parse(&genesis)?);
        {
            let mut q = tx
                .prepare("SELECT seq,payload FROM events ORDER BY seq")
                .map_err(storage)?;
            let mut rows = q.query([]).map_err(storage)?;
            while let Some(row) = rows.next().map_err(storage)? {
                let seq: i64 = row.get(0).map_err(storage)?;
                let bytes: String = row.get(1).map_err(storage)?;
                if seq != journal.events.len() as i64 + 1 {
                    return Err(storage("Broken journal sequence"));
                }
                journal.check_size(bytes.len())?;
                let event: Event = serde_json::from_str(&bytes).map_err(storage)?;
                journal.bytes += bytes.len();
                journal.events.push(event);
            }
        }
        tx.commit().map_err(storage)?;
        if !detach {
            journal.db = Some(db);
        }
        Ok((source, journal))
    }
}
