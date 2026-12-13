use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Service(#[from] congressional::error::Error),
    #[error("database error")]
    Db(#[from] rusqlite::Error),
    #[error(
        "database schema version {found} is newer than this version of congressional knows ({known})"
    )]
    SchemaTooNew { found: u32, known: u32 },
    #[error("corrupt database: {table} {key}: {detail}")]
    Corrupt {
        table: &'static str,
        key: String,
        detail: String,
    },
    #[error("creating {}", path.display())]
    CreateDir { path: PathBuf, source: io::Error },
    #[error(
        "no data directory: set HOME, XDG_DATA_HOME, or CONGRESSIONAL_DATA_DIR, or give a database path"
    )]
    NoDataDir,
    #[error("no cache at {} (run once without --offline)", path.display())]
    NoDatabase { path: PathBuf },
    #[error("not cached: {what} (run without --offline)")]
    NotFound { what: String },
    #[error("refresh needs the network")]
    Offline,
}

pub type Result<T> = std::result::Result<T, Error>;
