mod queries;

use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use log::debug;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

use crate::error::{Error, Result};

pub use queries::Writer;

const MIGRATIONS: &[&str] = &[MIGRATION_1];

const MIGRATION_1: &str = "
-- Raw response bodies. Kept so normalized tables can be rebuilt later
-- without refetching.
CREATE TABLE http_cache (
  url           TEXT PRIMARY KEY,      -- canonical, key-free
  status        INTEGER NOT NULL,
  etag          TEXT,                  -- unused in MVP
  last_modified TEXT,                  -- unused in MVP
  fetched_at    INTEGER NOT NULL,      -- unix seconds
  body          BLOB NOT NULL
);

CREATE TABLE collections (
  key        TEXT PRIMARY KEY,         -- 'members:current', 'sponsored:L000174'
  fetched_at INTEGER NOT NULL
);

CREATE TABLE members (
  bioguide_id             TEXT PRIMARY KEY,
  name                    TEXT NOT NULL,   -- direct order
  name_inverted           TEXT NOT NULL,
  party_name              TEXT NOT NULL,
  state_code              TEXT NOT NULL,
  district                INTEGER,         -- NULL for senators, at-large members, and delegates
  chamber                 TEXT NOT NULL,   -- from the most recent term
  image_url               TEXT,
  honorific               TEXT,            -- detail only from here down to cosponsored_count
  party_code              TEXT,
  member_type             TEXT,
  birth_year              INTEGER,
  official_url            TEXT,
  office_address          TEXT,
  phone                   TEXT,
  sponsored_count         INTEGER,
  cosponsored_count       INTEGER,
  is_current              INTEGER NOT NULL,
  left_office_detected_at INTEGER,
  detail_fetched_at       INTEGER,         -- NULL if only list-level data
  fetched_at              INTEGER NOT NULL -- last write of the list-level columns
);

CREATE TABLE member_terms (
  bioguide_id TEXT NOT NULL REFERENCES members(bioguide_id),
  seq         INTEGER NOT NULL,            -- order within the member, oldest first
  chamber     TEXT NOT NULL,
  congress    INTEGER,                     -- NULL for list-only (stint) terms
  start_year  INTEGER NOT NULL,
  end_year    INTEGER,
  PRIMARY KEY (bioguide_id, seq)
);

CREATE TABLE bills (
  bill_key           TEXT PRIMARY KEY,     -- BillId Display
  congress           INTEGER NOT NULL,
  bill_type          TEXT NOT NULL,
  number             INTEGER NOT NULL,
  title              TEXT,
  introduced         TEXT NOT NULL,        -- ISO date
  policy_area        TEXT,
  latest_action_date TEXT,
  latest_action_text TEXT,
  fetched_at         INTEGER NOT NULL,
  CHECK ((latest_action_date IS NULL) = (latest_action_text IS NULL))
);

CREATE TABLE sponsorships (
  bioguide_id TEXT NOT NULL,
  bill_key    TEXT NOT NULL REFERENCES bills(bill_key),
  kind        TEXT NOT NULL CHECK (kind IN ('sponsor', 'cosponsor')),
  PRIMARY KEY (bioguide_id, bill_key, kind)
);
";

pub struct Db {
    conn: Connection,
}

#[derive(Clone, Debug)]
pub struct Stored<T> {
    pub value: T,
    pub fetched_at: Timestamp,
    pub detail_fetched_at: Option<Timestamp>,
}

impl Db {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        debug!("opening cache {}", path.display());
        Self::init(Connection::open(path)?)
    }

    // Creates the parent directory if needed.
    pub fn create(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|source| Error::CreateDir {
                path: dir.to_owned(),
                source,
            })?;
        }
        Self::open(path)
    }

    // For offline use: never creates the file, so a fresh machine gets a clear error.
    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if !path.exists() {
            return Err(Error::NoDatabase {
                path: path.to_owned(),
            });
        }
        debug!("opening existing cache {}", path.display());
        let flags = OpenFlags::default().difference(OpenFlags::SQLITE_OPEN_CREATE);
        Self::init(Connection::open_with_flags(path, flags)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        // An in-memory database stays in "memory" mode; that's fine.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn write<T>(&mut self, f: impl FnOnce(&Writer) -> Result<T>) -> Result<T> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = f(&Writer::new(&tx))?;
        tx.commit()?;
        Ok(value)
    }
}

// $CONGRESSIONAL_DATA_DIR/congressional.db, else $XDG_DATA_HOME/congressional/congressional.db, else ~/.local/share/congressional/congressional.db.
pub fn default_path() -> Result<PathBuf> {
    let var = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = var("CONGRESSIONAL_DATA_DIR") {
        return Ok(dir.join("congressional.db"));
    }
    // XDG: a relative XDG_DATA_HOME is invalid and ignored.
    let data_home = var("XDG_DATA_HOME")
        .filter(|dir| dir.is_absolute())
        .or_else(|| var("HOME").map(|home| home.join(".local/share")))
        .ok_or(Error::NoDataDir)?;
    Ok(data_home.join("congressional").join("congressional.db"))
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let known = MIGRATIONS.len() as u32;
    if schema_version(conn, known)? == known {
        return Ok(());
    }
    // Check again under the write lock: another process may have migrated.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = schema_version(&tx, known)?;
    for (version, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        debug!("applying cache migration {}", version + 1);
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", known)?;
    tx.commit()?;
    Ok(())
}

fn schema_version(conn: &Connection, known: u32) -> Result<u32> {
    let found: u32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if found > known {
        return Err(Error::SchemaTooNew { found, known });
    }
    Ok(found)
}
