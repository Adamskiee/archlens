use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use crate::facts::{DiagnosticSeverity, FileFacts, ScanDiagnostic};
use crate::{ArchGraph, Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};

const SCHEMA_VERSION: &str = "1";
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Errors returned by the SQLite incremental graph store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Io {
        path: Option<PathBuf>,
        message: String,
    },
    Sqlite {
        message: String,
    },
    Serialization {
        message: String,
    },
    CacheDirUnavailable,
    SchemaVersionMismatch {
        found: String,
        expected: String,
    },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io {
                path: Some(path),
                message,
            } => write!(f, "I/O error at {}: {message}", path.display()),
            StoreError::Io {
                path: None,
                message,
            } => write!(f, "I/O error: {message}"),
            StoreError::Sqlite { message } => write!(f, "SQLite error: {message}"),
            StoreError::Serialization { message } => write!(f, "serialization error: {message}"),
            StoreError::CacheDirUnavailable => {
                write!(f, "could not determine OS cache directory for ArchLens")
            }
            StoreError::SchemaVersionMismatch { found, expected } => write!(
                f,
                "unsupported graph store schema version {found} (expected {expected})"
            ),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(err: rusqlite::Error) -> Self {
        StoreError::Sqlite {
            message: err.to_string(),
        }
    }
}

/// Inputs for an atomic incremental graph store update.
pub struct IncrementalUpdate<'a> {
    pub upserted_facts: &'a [FileFacts],
    pub removed_files: &'a [(&'a str, &'a str)],
    pub resolved_graph: &'a ArchGraph,
    pub diagnostics: &'a [ScanDiagnostic],
}

/// Persistent SQLite WAL-mode store for file-scoped facts and materialized graph snapshots.
pub struct GraphStore {
    conn: Connection,
    db_path: PathBuf,
}

fn fnv1a_64_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x00000100000001b3);
    }
    format!("{hash:016x}")
}

fn normalize_posix_path(path: &str) -> String {
    path.replace('\\', "/")
}

fn os_cache_dir() -> Result<PathBuf, StoreError> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or(StoreError::CacheDirUnavailable)
    }

    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join("Library").join("Caches"))
            .ok_or(StoreError::CacheDirUnavailable)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(xdg));
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join(".cache"))
            .ok_or(StoreError::CacheDirUnavailable)
    }
}

/// Computes the default worktree-isolated SQLite cache path under the OS user cache directory.
pub fn default_cache_path(project_root: &Path) -> Result<PathBuf, StoreError> {
    let canonical = fs::canonicalize(project_root).map_err(|err| StoreError::Io {
        path: Some(project_root.to_path_buf()),
        message: err.to_string(),
    })?;
    let hash = fnv1a_64_hex(canonical.to_string_lossy().as_bytes());
    Ok(os_cache_dir()?.join("archlens").join(hash).join("graph.db"))
}

fn current_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn confidence_to_str(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Detected => "detected",
        Confidence::Inferred => "inferred",
    }
}

fn confidence_from_str(raw: &str) -> Confidence {
    match raw {
        "inferred" => Confidence::Inferred,
        _ => Confidence::Detected,
    }
}

fn severity_to_str(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::Warning => "warning",
        DiagnosticSeverity::Error => "error",
    }
}

fn severity_from_str(raw: &str) -> DiagnosticSeverity {
    match raw {
        "error" => DiagnosticSeverity::Error,
        _ => DiagnosticSeverity::Warning,
    }
}

impl GraphStore {
    /// Opens or creates a SQLite WAL-mode graph store at `db_path`.
    pub fn open(db_path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let db_path = db_path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|err| StoreError::Io {
                path: Some(parent.to_path_buf()),
                message: err.to_string(),
            })?;
        }

        let conn = Connection::open(&db_path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

        let store = Self { conn, db_path };
        store.init_schema()?;
        Ok(store)
    }

    /// Opens the default worktree-isolated store for `project_root` and records its canonical path.
    pub fn open_for_worktree(project_root: &Path) -> Result<Self, StoreError> {
        let canonical = fs::canonicalize(project_root).map_err(|err| StoreError::Io {
            path: Some(project_root.to_path_buf()),
            message: err.to_string(),
        })?;
        let db_path = default_cache_path(&canonical)?;
        let store = Self::open(db_path)?;
        store.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params!["worktree_root", canonical.to_string_lossy()],
        )?;
        Ok(store)
    }

    /// Returns the filesystem path to the underlying SQLite database file.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn init_schema(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS file_facts (
                 adapter       TEXT NOT NULL,
                 relative_path TEXT NOT NULL,
                 content_hash  TEXT NOT NULL,
                 facts_json    TEXT NOT NULL,
                 updated_at    INTEGER NOT NULL,
                 PRIMARY KEY (adapter, relative_path)
             );
             CREATE INDEX IF NOT EXISTS idx_file_facts_lookup
                 ON file_facts (adapter, relative_path, content_hash);
             CREATE TABLE IF NOT EXISTS nodes (
                 id           TEXT PRIMARY KEY,
                 label        TEXT NOT NULL,
                 layer        TEXT NOT NULL,
                 domain       TEXT,
                 file         TEXT,
                 line         INTEGER,
                 signals_json TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS edges (
                 from_id     TEXT NOT NULL,
                 to_id       TEXT NOT NULL,
                 kind        TEXT NOT NULL,
                 confidence  TEXT NOT NULL,
                 label       TEXT,
                 from_method TEXT,
                 file        TEXT,
                 line        INTEGER
             );
             CREATE INDEX IF NOT EXISTS idx_edges_from ON edges (from_id);
             CREATE INDEX IF NOT EXISTS idx_edges_to   ON edges (to_id);
             CREATE TABLE IF NOT EXISTS diagnostics (
                 id       INTEGER PRIMARY KEY AUTOINCREMENT,
                 severity TEXT NOT NULL,
                 adapter  TEXT NOT NULL,
                 path     TEXT,
                 message  TEXT NOT NULL
             );",
        )?;

        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;

        match existing {
            None => {
                self.conn.execute(
                    "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)",
                    params![SCHEMA_VERSION],
                )?;
            }
            Some(found) if found != SCHEMA_VERSION => {
                return Err(StoreError::SchemaVersionMismatch {
                    found,
                    expected: SCHEMA_VERSION.to_string(),
                });
            }
            Some(_) => {}
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "archlens-store-{prefix}-{}-{nanos}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn open_initializes_wal_mode_pragmas_and_schema_version() {
        let temp = TempDir::new("open-wal");
        let db_path = temp.path.join("nested").join("graph.db");

        let store = GraphStore::open(&db_path).expect("open store");
        assert_eq!(store.db_path(), db_path.as_path());
        assert!(db_path.exists());

        let journal_mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .expect("query journal_mode");
        assert_eq!(journal_mode.to_lowercase(), "wal");

        let synchronous: i64 = store
            .conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .expect("query synchronous");
        assert_eq!(synchronous, 1);

        let foreign_keys: i64 = store
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .expect("query foreign_keys");
        assert_eq!(foreign_keys, 1);

        let schema_version: String = store
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("query schema_version");
        assert_eq!(schema_version, SCHEMA_VERSION);

        for table in ["meta", "file_facts", "nodes", "edges", "diagnostics"] {
            let count: i64 = store
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |row| row.get(0),
                )
                .expect("query sqlite_master");
            assert_eq!(count, 1, "expected table {table} to exist");
        }
    }

    #[test]
    fn open_rejects_mismatched_schema_version() {
        let temp = TempDir::new("schema-mismatch");
        let db_path = temp.path.join("graph.db");

        {
            let store = GraphStore::open(&db_path).expect("initial open");
            store
                .conn
                .execute(
                    "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
                    [],
                )
                .expect("tamper schema_version");
        }

        let err = match GraphStore::open(&db_path) {
            Ok(_) => panic!("expected schema mismatch error"),
            Err(err) => err,
        };
        assert_eq!(
            err,
            StoreError::SchemaVersionMismatch {
                found: "99".to_string(),
                expected: SCHEMA_VERSION.to_string(),
            }
        );
    }

    #[test]
    fn default_cache_path_isolates_distinct_worktrees() {
        let wt1 = TempDir::new("wt1");
        let wt2 = TempDir::new("wt2");

        let p1 = default_cache_path(&wt1.path).expect("cache path 1");
        let p1_again = default_cache_path(&wt1.path).expect("cache path 1 repeat");
        let p2 = default_cache_path(&wt2.path).expect("cache path 2");

        assert_eq!(p1, p1_again);
        assert_ne!(p1, p2);
        assert_eq!(
            p1.file_name().and_then(|n| n.to_str()),
            Some("graph.db")
        );
    }

    #[test]
    fn default_cache_path_errors_on_missing_directory() {
        let missing = std::env::temp_dir().join("archlens-does-not-exist-xyz-987654321");
        let err = default_cache_path(&missing).expect_err("missing path should error");
        assert!(matches!(err, StoreError::Io { .. }));
    }

    #[test]
    fn open_for_worktree_records_canonical_worktree_root() {
        let wt = TempDir::new("open-worktree");
        let canonical = fs::canonicalize(&wt.path).expect("canonicalize");
        let expected_db = default_cache_path(&wt.path).expect("expected db path");

        let store = GraphStore::open_for_worktree(&wt.path).expect("open_for_worktree");
        assert_eq!(store.db_path(), expected_db.as_path());

        let recorded_root: String = store
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'worktree_root'",
                [],
                |row| row.get(0),
            )
            .expect("query worktree_root");
        assert_eq!(recorded_root, canonical.to_string_lossy());

        drop(store);
        if let Some(cache_dir) = expected_db.parent() {
            let _ = fs::remove_dir_all(cache_dir);
        }
    }
}
