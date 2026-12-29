use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use crate::facts::{DiagnosticSeverity, FileFacts, ScanDiagnostic};
use crate::{ArchGraph, Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};

const SCHEMA_VERSION: &str = "2";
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
                write!(f, "could not determine OS cache directory for ArchSeam")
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
    cache_path_for_canonical(&canonical)
}

fn cache_path_for_canonical(canonical: &Path) -> Result<PathBuf, StoreError> {
    let hash = fnv1a_64_hex(canonical.to_string_lossy().as_bytes());
    Ok(os_cache_dir()?.join("archseam").join(hash).join("graph.db"))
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

fn confidence_from_str(raw: &str) -> Result<Confidence, StoreError> {
    match raw {
        "detected" => Ok(Confidence::Detected),
        "inferred" => Ok(Confidence::Inferred),
        other => Err(StoreError::Serialization {
            message: format!("unknown confidence value: {other}"),
        }),
    }
}

fn severity_to_str(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::Warning => "warning",
        DiagnosticSeverity::Error => "error",
    }
}

fn severity_from_str(raw: &str) -> Result<DiagnosticSeverity, StoreError> {
    match raw {
        "warning" => Ok(DiagnosticSeverity::Warning),
        "error" => Ok(DiagnosticSeverity::Error),
        other => Err(StoreError::Serialization {
            message: format!("unknown diagnostic severity: {other}"),
        }),
    }
}

fn parse_line_number(line: Option<i64>) -> Result<Option<u32>, StoreError> {
    line.map(|v| {
        u32::try_from(v).map_err(|_| StoreError::Serialization {
            message: format!("invalid line number: {v}"),
        })
    })
    .transpose()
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
        let db_path = cache_path_for_canonical(&canonical)?;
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

    /// Ensures the stored extractor cache version matches `version`.
    ///
    /// When the stored version is missing or differs from `version`, cached
    /// `file_facts` and materialized graph tables (`nodes`, `edges`, `diagnostics`)
    /// are cleared atomically, the stored version is updated, and `Ok(true)` is
    /// returned so callers perform a full re-extraction. `schema_version` is left
    /// untouched because it tracks only the SQLite table structure.
    pub fn ensure_extractor_version(&mut self, version: &str) -> Result<bool, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored: Option<String> = tx
            .query_row(
                "SELECT value FROM meta WHERE key = 'extractor_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;

        if stored.as_deref() == Some(version) {
            return Ok(false);
        }

        tx.execute("DELETE FROM file_facts", [])?;
        tx.execute("DELETE FROM nodes", [])?;
        tx.execute("DELETE FROM edges", [])?;
        tx.execute("DELETE FROM diagnostics", [])?;
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('extractor_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![version],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Returns cached Stage-1 facts when `(adapter, relative_path, content_hash)` matches exactly.
    pub fn get_file_facts(
        &self,
        adapter: &str,
        relative_path: &str,
        content_hash: &str,
    ) -> Result<Option<FileFacts>, StoreError> {
        let normalized = normalize_posix_path(relative_path);
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT facts_json FROM file_facts
                 WHERE adapter = ?1 AND relative_path = ?2 AND content_hash = ?3",
                params![adapter, normalized, content_hash],
                |row| row.get(0),
            )
            .optional()?;

        match raw {
            Some(json) => {
                let facts: FileFacts =
                    serde_json::from_str(&json).map_err(|err| StoreError::Serialization {
                        message: err.to_string(),
                    })?;
                Ok(Some(facts))
            }
            None => Ok(None),
        }
    }

    /// Lists all cached `relative_path -> content_hash` pairs for `adapter`.
    pub fn list_cached_hashes(
        &self,
        adapter: &str,
    ) -> Result<BTreeMap<String, String>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT relative_path, content_hash FROM file_facts
             WHERE adapter = ?1
             ORDER BY relative_path ASC",
        )?;
        let rows = stmt.query_map(params![adapter], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (path, hash) = row?;
            out.insert(path, hash);
        }
        Ok(out)
    }

    /// Loads all stored Stage-1 file facts in deterministic `(adapter, relative_path)` order.
    pub fn load_all_file_facts(&self) -> Result<Vec<FileFacts>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT facts_json FROM file_facts
             ORDER BY adapter ASC, relative_path ASC",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut facts = Vec::new();
        for row in rows {
            let json = row?;
            let item: FileFacts =
                serde_json::from_str(&json).map_err(|err| StoreError::Serialization {
                    message: err.to_string(),
                })?;
            facts.push(item);
        }
        Ok(facts)
    }

    /// Atomically replaces all file facts, nodes, edges, and diagnostics in one WAL transaction.
    pub fn save(
        &mut self,
        graph: &ArchGraph,
        file_facts: &[FileFacts],
        diagnostics: &[ScanDiagnostic],
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM file_facts", [])?;
        upsert_facts(&tx, file_facts)?;
        replace_materialized(&tx, graph, diagnostics)?;
        tx.commit()?;
        Ok(())
    }

    /// Atomically applies incremental file fact changes and replaces materialized graph tables
    /// so stale cross-file edges from modified or deleted files are always dropped.
    pub fn apply_incremental(&mut self, update: &IncrementalUpdate<'_>) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        {
            let mut del_stmt =
                tx.prepare("DELETE FROM file_facts WHERE adapter = ?1 AND relative_path = ?2")?;
            for (adapter, path) in update.removed_files {
                let normalized = normalize_posix_path(path);
                del_stmt.execute(params![adapter, normalized])?;
            }
        }

        upsert_facts(&tx, update.upserted_facts)?;
        replace_materialized(&tx, update.resolved_graph, update.diagnostics)?;
        tx.commit()?;
        Ok(())
    }

    /// Loads the materialized `ArchGraph` from the `nodes` and `edges` tables.
    pub fn load_graph(&self) -> Result<ArchGraph, StoreError> {
        let mut graph = ArchGraph::new();
        // Deferred read-only transaction pins both SELECTs to the same WAL snapshot.
        let tx = self.conn.unchecked_transaction()?;

        {
            let mut stmt = tx.prepare(
                "SELECT id, label, layer, domain, file, line, signals_json, symbols_json
                 FROM nodes
                 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                let layer_raw: String = row.get(2)?;
                let line: Option<i64> = row.get(5)?;
                let signals_json: String = row.get(6)?;
                let symbols_json: String = row.get(7)?;
                Ok((
                    Node {
                        id: row.get(0)?,
                        label: row.get(1)?,
                        layer: Layer::from_raw(layer_raw),
                        domain: row.get(3)?,
                        file: row.get(4)?,
                        line: None,
                        signals: RuntimeSignals::default(),
                        symbols: Vec::new(),
                    },
                    line,
                    signals_json,
                    symbols_json,
                ))
            })?;

            for row in rows {
                let (mut node, line, signals_json, symbols_json) = row?;
                node.line = parse_line_number(line)?;
                node.signals = serde_json::from_str(&signals_json).map_err(|err| {
                    StoreError::Serialization {
                        message: err.to_string(),
                    }
                })?;
                node.symbols = serde_json::from_str(&symbols_json).map_err(|err| {
                    StoreError::Serialization {
                        message: err.to_string(),
                    }
                })?;
                graph.add_node(node);
            }
        }

        {
            let mut stmt = tx.prepare(
                "SELECT from_id, to_id, kind, confidence, label, from_method, file, line
                 FROM edges
                 ORDER BY rowid ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                let kind_raw: String = row.get(2)?;
                let conf_raw: String = row.get(3)?;
                let line: Option<i64> = row.get(7)?;
                Ok((
                    Edge {
                        from: row.get(0)?,
                        to: row.get(1)?,
                        kind: EdgeKind::from_raw(kind_raw),
                        confidence: Confidence::Detected,
                        label: row.get(4)?,
                        from_method: row.get(5)?,
                        file: row.get(6)?,
                        line: None,
                    },
                    conf_raw,
                    line,
                ))
            })?;

            for row in rows {
                let (mut edge, conf_raw, line) = row?;
                edge.confidence = confidence_from_str(&conf_raw)?;
                edge.line = parse_line_number(line)?;
                graph.add_edge(edge);
            }
        }

        drop(tx);
        Ok(graph)
    }

    /// Loads persisted non-fatal scan diagnostics in insertion order.
    pub fn load_diagnostics(&self) -> Result<Vec<ScanDiagnostic>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT severity, adapter, path, message
             FROM diagnostics
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;

        let mut out = Vec::new();
        for row in rows {
            let (sev_raw, adapter, path, message) = row?;
            out.push(ScanDiagnostic {
                severity: severity_from_str(&sev_raw)?,
                adapter,
                path,
                message,
            });
        }
        Ok(out)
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
                 signals_json TEXT NOT NULL,
                 symbols_json TEXT NOT NULL DEFAULT '[]'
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

        self.conn.execute(
            "INSERT OR IGNORE INTO meta (key, value) VALUES ('schema_version', ?1)",
            params![SCHEMA_VERSION],
        )?;

        let found: String = self.conn.query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )?;

        if found != SCHEMA_VERSION {
            let found_ver = found.parse::<u32>().ok();
            let expected_ver = SCHEMA_VERSION
                .parse::<u32>()
                .expect("numeric schema version");
            if let Some(old_ver) = found_ver.filter(|&v| v < expected_ver) {
                self.migrate_stale_cache(old_ver)?;
            } else {
                return Err(StoreError::SchemaVersionMismatch {
                    found,
                    expected: SCHEMA_VERSION.to_string(),
                });
            }
        }

        self.ensure_nodes_symbols_column()?;

        Ok(())
    }

    /// Rebuilds stale older-version cache tables atomically so callers can re-scan without errors.
    fn migrate_stale_cache(&self, _from_version: u32) -> Result<(), StoreError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM file_facts", [])?;
        tx.execute("DELETE FROM edges", [])?;
        tx.execute("DELETE FROM diagnostics", [])?;
        tx.execute("DROP TABLE IF EXISTS nodes", [])?;
        tx.execute_batch(
            "CREATE TABLE nodes (
                 id           TEXT PRIMARY KEY,
                 label        TEXT NOT NULL,
                 layer        TEXT NOT NULL,
                 domain       TEXT,
                 file         TEXT,
                 line         INTEGER,
                 signals_json TEXT NOT NULL,
                 symbols_json TEXT NOT NULL DEFAULT '[]'
             );",
        )?;
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            params![SCHEMA_VERSION],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn ensure_nodes_symbols_column(&self) -> Result<(), StoreError> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(nodes)")?;
        let has_symbols = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|name| name == "symbols_json");
        if !has_symbols {
            self.conn.execute(
                "ALTER TABLE nodes ADD COLUMN symbols_json TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
        }
        Ok(())
    }
}

fn upsert_facts(tx: &rusqlite::Transaction<'_>, facts: &[FileFacts]) -> Result<(), StoreError> {
    let now = current_epoch_seconds();
    let mut stmt = tx.prepare(
        "INSERT INTO file_facts (adapter, relative_path, content_hash, facts_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(adapter, relative_path) DO UPDATE SET
             content_hash = excluded.content_hash,
             facts_json = excluded.facts_json,
             updated_at = excluded.updated_at",
    )?;
    for fact in facts {
        let normalized_path = normalize_posix_path(&fact.path);
        let json = if normalized_path != fact.path {
            let mut normalized_fact = fact.clone();
            normalized_fact.path = normalized_path.clone();
            serde_json::to_string(&normalized_fact)
        } else {
            serde_json::to_string(fact)
        }
        .map_err(|err| StoreError::Serialization {
            message: err.to_string(),
        })?;
        stmt.execute(params![
            fact.adapter,
            normalized_path,
            fact.content_hash,
            json,
            now
        ])?;
    }
    Ok(())
}

fn replace_materialized(
    tx: &rusqlite::Transaction<'_>,
    graph: &ArchGraph,
    diagnostics: &[ScanDiagnostic],
) -> Result<(), StoreError> {
    tx.execute("DELETE FROM nodes", [])?;
    tx.execute("DELETE FROM edges", [])?;
    tx.execute("DELETE FROM diagnostics", [])?;

    {
        let mut node_stmt = tx.prepare(
            "INSERT INTO nodes (id, label, layer, domain, file, line, signals_json, symbols_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for node in graph.nodes() {
            let signals_json =
                serde_json::to_string(&node.signals).map_err(|err| StoreError::Serialization {
                    message: err.to_string(),
                })?;
            let symbols_json =
                serde_json::to_string(&node.symbols).map_err(|err| StoreError::Serialization {
                    message: err.to_string(),
                })?;
            node_stmt.execute(params![
                node.id,
                node.label,
                node.layer.as_str(),
                node.domain,
                node.file,
                node.line.map(i64::from),
                signals_json,
                symbols_json,
            ])?;
        }
    }

    {
        let mut edge_stmt = tx.prepare(
            "INSERT INTO edges (from_id, to_id, kind, confidence, label, from_method, file, line)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for edge in graph.edges() {
            edge_stmt.execute(params![
                edge.from,
                edge.to,
                edge.kind.as_str(),
                confidence_to_str(edge.confidence),
                edge.label,
                edge.from_method,
                edge.file,
                edge.line.map(i64::from),
            ])?;
        }
    }

    {
        let mut diag_stmt = tx.prepare(
            "INSERT INTO diagnostics (severity, adapter, path, message)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for diag in diagnostics {
            diag_stmt.execute(params![
                severity_to_str(diag.severity),
                diag.adapter,
                diag.path.as_deref().map(normalize_posix_path),
                diag.message,
            ])?;
        }
    }

    Ok(())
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
                "archseam-store-{prefix}-{}-{nanos}-{seq}",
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
        assert_eq!(p1.file_name().and_then(|n| n.to_str()), Some("graph.db"));

        #[cfg(unix)]
        {
            let link_parent = TempDir::new("wt-symlink-parent");
            let link_path = link_parent.path.join("wt1-link");
            std::os::unix::fs::symlink(&wt1.path, &link_path).expect("create symlink");
            let p1_via_symlink = default_cache_path(&link_path).expect("symlink cache path");
            assert_eq!(p1, p1_via_symlink);
        }
    }

    #[test]
    fn default_cache_path_errors_on_missing_directory() {
        let missing = std::env::temp_dir().join("archseam-does-not-exist-xyz-987654321");
        let err = default_cache_path(&missing).expect_err("missing path should error");
        assert!(matches!(err, StoreError::Io { .. }));
    }

    #[test]
    fn open_for_worktree_records_canonical_worktree_root() {
        struct CacheDirGuard(Option<PathBuf>);
        impl Drop for CacheDirGuard {
            fn drop(&mut self) {
                if let Some(dir) = &self.0 {
                    let _ = fs::remove_dir_all(dir);
                }
            }
        }

        let wt = TempDir::new("open-worktree");
        let canonical = fs::canonicalize(&wt.path).expect("canonicalize");
        let expected_db = default_cache_path(&wt.path).expect("expected db path");
        let _cache_guard = CacheDirGuard(expected_db.parent().map(Path::to_path_buf));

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
    }

    fn make_node(id: &str, label: &str, layer: Layer, file: &str) -> Node {
        Node {
            id: id.to_string(),
            label: label.to_string(),
            layer,
            domain: Some("Billing".to_string()),
            file: Some(file.to_string()),
            line: Some(12),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        }
    }

    fn make_facts(
        adapter: &str,
        path: &str,
        hash: &str,
        nodes: Vec<Node>,
        edges: Vec<Edge>,
    ) -> FileFacts {
        FileFacts {
            adapter: adapter.to_string(),
            path: path.to_string(),
            content_hash: hash.to_string(),
            nodes,
            edges,
            link_refs: Vec::new(),
            diagnostics: Vec::new(),
            symbols: Vec::new(),
        }
    }

    #[test]
    fn save_and_load_round_trip_preserves_graph_signals_edges_and_diagnostics() {
        let temp = TempDir::new("round-trip");
        let db_path = temp.path.join("graph.db");
        let mut store = GraphStore::open(&db_path).expect("open store");

        let mut ext = BTreeMap::new();
        let mut laravel_ext = BTreeMap::new();
        laravel_ext.insert("guard".to_string(), serde_json::json!("auth:sanctum"));
        laravel_ext.insert("retries".to_string(), serde_json::json!(3));
        ext.insert("laravel".to_string(), laravel_ext);

        let mut service_node = make_node(
            "service:ChargeInvoice",
            "ChargeInvoice",
            Layer::Service,
            "app/Services/ChargeInvoice.php",
        );
        service_node.signals = RuntimeSignals {
            has_lifecycle_hook: true,
            uses_transaction: true,
            uses_row_lock: true,
            uses_after_commit: false,
            extensions: ext,
        };

        let controller_node = make_node(
            "controller:InvoiceController",
            "InvoiceController",
            Layer::Controller,
            "app/Http/Controllers/InvoiceController.php",
        );
        let route_node = make_node(
            "route:POST /invoices",
            "POST /invoices",
            Layer::Route,
            "routes/api.php",
        );

        let mut graph = ArchGraph::new();
        graph.add_node(route_node);
        graph.add_node(controller_node);
        graph.add_node(service_node.clone());

        graph.add_edge(Edge {
            from: "route:POST /invoices".to_string(),
            to: "controller:InvoiceController".to_string(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: Some("store".to_string()),
            from_method: None,
            file: Some("routes/api.php".to_string()),
            line: Some(25),
        });
        graph.add_edge(Edge {
            from: "controller:InvoiceController".to_string(),
            to: "service:ChargeInvoice".to_string(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Inferred,
            label: Some("charge".to_string()),
            from_method: Some("store".to_string()),
            file: Some("app/Http/Controllers/InvoiceController.php".to_string()),
            line: Some(41),
        });

        let diagnostics = vec![
            ScanDiagnostic {
                severity: DiagnosticSeverity::Warning,
                adapter: "php".to_string(),
                path: Some("app/Legacy/Old.php".to_string()),
                message: "dynamic class resolution".to_string(),
            },
            ScanDiagnostic {
                severity: DiagnosticSeverity::Error,
                adapter: "ts".to_string(),
                path: None,
                message: "syntax error in snippet".to_string(),
            },
        ];

        store.save(&graph, &[], &diagnostics).expect("save graph");

        let loaded = store.load_graph().expect("load graph");
        assert_eq!(loaded.node_count(), 3);
        assert_eq!(loaded.edge_count(), 2);

        let loaded_service = loaded.node("service:ChargeInvoice").expect("service node");
        assert_eq!(loaded_service, &service_node);

        let loaded_edges = loaded.edges();
        assert_eq!(loaded_edges.len(), 2);
        assert!(loaded_edges.iter().any(|e| {
            e.from == "route:POST /invoices"
                && e.to == "controller:InvoiceController"
                && e.kind == EdgeKind::RouteAction
                && e.confidence == Confidence::Detected
                && e.label.as_deref() == Some("store")
                && e.from_method.is_none()
                && e.file.as_deref() == Some("routes/api.php")
                && e.line == Some(25)
        }));
        assert!(loaded_edges.iter().any(|e| {
            e.from == "controller:InvoiceController"
                && e.to == "service:ChargeInvoice"
                && e.kind == EdgeKind::Calls
                && e.confidence == Confidence::Inferred
                && e.label.as_deref() == Some("charge")
                && e.from_method.as_deref() == Some("store")
                && e.file.as_deref() == Some("app/Http/Controllers/InvoiceController.php")
                && e.line == Some(41)
        }));

        let loaded_diags = store.load_diagnostics().expect("load diagnostics");
        assert_eq!(loaded_diags, diagnostics);
    }

    #[test]
    fn get_file_facts_matches_exact_content_hash() {
        let temp = TempDir::new("exact-hash");
        let db_path = temp.path.join("graph.db");
        let mut store = GraphStore::open(&db_path).expect("open store");

        let facts = make_facts(
            "php",
            "app/Services/Billing.php",
            "sha256:abc123",
            vec![make_node(
                "service:Billing",
                "Billing",
                Layer::Service,
                "app/Services/Billing.php",
            )],
            Vec::new(),
        );

        store
            .save(&ArchGraph::new(), std::slice::from_ref(&facts), &[])
            .expect("save facts");

        let hit = store
            .get_file_facts("php", "app/Services/Billing.php", "sha256:abc123")
            .expect("query hit");
        assert_eq!(hit, Some(facts));

        let miss_hash = store
            .get_file_facts("php", "app/Services/Billing.php", "sha256:different")
            .expect("query miss hash");
        assert_eq!(miss_hash, None);

        let miss_adapter = store
            .get_file_facts("ts", "app/Services/Billing.php", "sha256:abc123")
            .expect("query miss adapter");
        assert_eq!(miss_adapter, None);
    }

    #[test]
    fn list_cached_hashes_scopes_by_adapter() {
        let temp = TempDir::new("scoped-hashes");
        let db_path = temp.path.join("graph.db");
        let mut store = GraphStore::open(&db_path).expect("open store");

        let facts = vec![
            make_facts("ts", "src/b.ts", "h_ts_b", Vec::new(), Vec::new()),
            make_facts("php", "app/Z.php", "h_php_z", Vec::new(), Vec::new()),
            make_facts("php", "app/A.php", "h_php_a", Vec::new(), Vec::new()),
            make_facts("ts", "src/a.ts", "h_ts_a", Vec::new(), Vec::new()),
        ];

        store
            .save(&ArchGraph::new(), &facts, &[])
            .expect("save facts");

        let php_hashes = store.list_cached_hashes("php").expect("php hashes");
        let mut expected_php = BTreeMap::new();
        expected_php.insert("app/A.php".to_string(), "h_php_a".to_string());
        expected_php.insert("app/Z.php".to_string(), "h_php_z".to_string());
        assert_eq!(php_hashes, expected_php);

        let ts_hashes = store.list_cached_hashes("ts").expect("ts hashes");
        let mut expected_ts = BTreeMap::new();
        expected_ts.insert("src/a.ts".to_string(), "h_ts_a".to_string());
        expected_ts.insert("src/b.ts".to_string(), "h_ts_b".to_string());
        assert_eq!(ts_hashes, expected_ts);

        let all_facts = store.load_all_file_facts().expect("load all facts");
        let ordered_keys: Vec<(&str, &str)> = all_facts
            .iter()
            .map(|f| (f.adapter.as_str(), f.path.as_str()))
            .collect();
        assert_eq!(
            ordered_keys,
            vec![
                ("php", "app/A.php"),
                ("php", "app/Z.php"),
                ("ts", "src/a.ts"),
                ("ts", "src/b.ts"),
            ]
        );
    }

    #[test]
    fn apply_incremental_drops_stale_cross_file_edges() {
        let temp = TempDir::new("incremental");
        let db_path = temp.path.join("graph.db");
        let mut store = GraphStore::open(&db_path).expect("open store");

        let node_a = make_node("node:A", "A", Layer::Controller, "app/A.php");
        let node_b = make_node("node:B", "B", Layer::Service, "app/B.php");
        let node_c = make_node("node:C", "C", Layer::Model, "app/C.php");

        let edge_ab = Edge {
            from: "node:A".to_string(),
            to: "node:B".to_string(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: Some("app/A.php".to_string()),
            line: Some(10),
        };
        let edge_bc = Edge {
            from: "node:B".to_string(),
            to: "node:C".to_string(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: Some("app/B.php".to_string()),
            line: Some(20),
        };

        let mut initial_graph = ArchGraph::new();
        initial_graph.add_node(node_a.clone());
        initial_graph.add_node(node_b.clone());
        initial_graph.add_node(node_c.clone());
        initial_graph.add_edge(edge_ab.clone());
        initial_graph.add_edge(edge_bc);

        let facts_a = make_facts(
            "php",
            "app/A.php",
            "hash_a1",
            vec![node_a.clone()],
            vec![edge_ab.clone()],
        );
        let facts_b = make_facts(
            "php",
            "app/B.php",
            "hash_b1",
            vec![node_b.clone()],
            Vec::new(),
        );
        let facts_c = make_facts("php", "app/C.php", "hash_c1", vec![node_c], Vec::new());

        store
            .save(
                &initial_graph,
                &[facts_a.clone(), facts_b, facts_c],
                &[ScanDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    adapter: "php".to_string(),
                    path: Some("app/C.php".to_string()),
                    message: "old warning".to_string(),
                }],
            )
            .expect("initial save");

        // Modify B (no longer calls C) and delete C. A stays unchanged in cache.
        let updated_b = make_facts(
            "php",
            "app/B.php",
            "hash_b2",
            vec![node_b.clone()],
            Vec::new(),
        );
        let mut updated_graph = ArchGraph::new();
        updated_graph.add_node(node_a);
        updated_graph.add_node(node_b);
        updated_graph.add_edge(edge_ab.clone());

        store
            .apply_incremental(&IncrementalUpdate {
                upserted_facts: std::slice::from_ref(&updated_b),
                removed_files: &[("php", "app/C.php")],
                resolved_graph: &updated_graph,
                diagnostics: &[],
            })
            .expect("apply incremental");

        let loaded_graph = store.load_graph().expect("load updated graph");
        assert_eq!(loaded_graph.node_count(), 2);
        assert!(loaded_graph.node("node:C").is_none());
        assert_eq!(loaded_graph.edges(), &[edge_ab]);
        assert!(store.load_diagnostics().expect("load diags").is_empty());

        // A's cached facts remain intact; B is updated; C is removed.
        assert_eq!(
            store
                .get_file_facts("php", "app/A.php", "hash_a1")
                .expect("query A"),
            Some(facts_a)
        );
        assert_eq!(
            store
                .get_file_facts("php", "app/B.php", "hash_b2")
                .expect("query B"),
            Some(updated_b)
        );
        assert_eq!(
            store
                .get_file_facts("php", "app/C.php", "hash_c1")
                .expect("query C"),
            None
        );
    }

    #[test]
    fn windows_backslashes_normalized_on_write_and_lookup() {
        let temp = TempDir::new("windows-paths");
        let db_path = temp.path.join("graph.db");
        let mut store = GraphStore::open(&db_path).expect("open store");

        let facts = make_facts(
            "php",
            "app\\Http\\UserController.php",
            "hash_win",
            Vec::new(),
            Vec::new(),
        );
        let diags = vec![ScanDiagnostic {
            severity: DiagnosticSeverity::Warning,
            adapter: "php".to_string(),
            path: Some("app\\Http\\UserController.php".to_string()),
            message: "normalized path warning".to_string(),
        }];

        store
            .save(&ArchGraph::new(), &[facts], &diags)
            .expect("save with backslashes");

        let found = store
            .get_file_facts("php", "app/Http/UserController.php", "hash_win")
            .expect("lookup with forward slashes")
            .expect("cached facts should exist");
        assert_eq!(found.path, "app/Http/UserController.php");

        let hashes = store.list_cached_hashes("php").expect("list hashes");
        assert_eq!(
            hashes
                .get("app/Http/UserController.php")
                .map(String::as_str),
            Some("hash_win")
        );

        let loaded_diags = store.load_diagnostics().expect("load diagnostics");
        assert_eq!(
            loaded_diags[0].path.as_deref(),
            Some("app/Http/UserController.php")
        );

        store
            .apply_incremental(&IncrementalUpdate {
                upserted_facts: &[],
                removed_files: &[("php", "app\\Http\\UserController.php")],
                resolved_graph: &ArchGraph::new(),
                diagnostics: &[],
            })
            .expect("remove with backslashes");

        assert!(store
            .list_cached_hashes("php")
            .expect("list after remove")
            .is_empty());
    }

    #[test]
    fn load_graph_and_diagnostics_reject_corrupt_enums_and_line_numbers() {
        let temp = TempDir::new("corrupt-decoding");
        let db_path = temp.path.join("graph.db");
        let store = GraphStore::open(&db_path).expect("open store");

        store
            .conn
            .execute(
                "INSERT INTO nodes (id, label, layer, domain, file, line, signals_json)
                 VALUES ('n1', 'N1', 'service', NULL, 'a.php', -1, '{}')",
                [],
            )
            .expect("insert negative node line");
        assert!(matches!(
            store.load_graph(),
            Err(StoreError::Serialization { .. })
        ));

        store
            .conn
            .execute("UPDATE nodes SET line = 4294967296 WHERE id = 'n1'", [])
            .expect("update overflow node line");
        assert!(matches!(
            store.load_graph(),
            Err(StoreError::Serialization { .. })
        ));

        store
            .conn
            .execute("UPDATE nodes SET line = 10 WHERE id = 'n1'", [])
            .expect("fix node line");
        store
            .conn
            .execute(
                "INSERT INTO edges (from_id, to_id, kind, confidence, label, from_method, file, line)
                 VALUES ('n1', 'n1', 'calls', 'bogus', NULL, NULL, 'a.php', 10)",
                [],
            )
            .expect("insert unknown confidence");
        assert!(matches!(
            store.load_graph(),
            Err(StoreError::Serialization { .. })
        ));

        store
            .conn
            .execute("UPDATE edges SET confidence = 'detected', line = -5", [])
            .expect("set negative edge line");
        assert!(matches!(
            store.load_graph(),
            Err(StoreError::Serialization { .. })
        ));

        store
            .conn
            .execute(
                "INSERT INTO diagnostics (severity, adapter, path, message)
                 VALUES ('fatal', 'php', NULL, 'bad')",
                [],
            )
            .expect("insert unknown severity");
        assert!(matches!(
            store.load_diagnostics(),
            Err(StoreError::Serialization { .. })
        ));
    }

    #[test]
    fn ensure_extractor_version_invalidates_cache_on_missing_or_mismatch() {
        let temp = TempDir::new("extractor-version");
        let db_path = temp.path.join("graph.db");
        let mut store = GraphStore::open(&db_path).expect("open store");

        let node = make_node("model:Order", "Order", Layer::Model, "app/Models/Order.php");
        let facts = make_facts(
            "laravel",
            "app/Models/Order.php",
            "hash-1",
            vec![node.clone()],
            Vec::new(),
        );
        let mut graph = ArchGraph::new();
        graph.add_node(node);
        let diags = vec![ScanDiagnostic {
            severity: DiagnosticSeverity::Warning,
            adapter: "laravel".to_string(),
            path: Some("app/Models/Order.php".to_string()),
            message: "sample".to_string(),
        }];

        store.save(&graph, &[facts], &diags).expect("seed store");

        // Missing version triggers invalidation and clears cached facts and materialized tables.
        assert!(store
            .ensure_extractor_version("1")
            .expect("first ensure_extractor_version"));
        assert!(store
            .load_all_file_facts()
            .expect("facts cleared")
            .is_empty());
        assert_eq!(store.load_graph().expect("graph cleared").node_count(), 0);
        assert!(store.load_diagnostics().expect("diags cleared").is_empty());

        let schema_version: String = store
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("query schema_version");
        assert_eq!(schema_version, SCHEMA_VERSION);

        // Matching version is a no-op and preserves newly saved data.
        let new_facts = make_facts(
            "laravel",
            "app/Models/Order.php",
            "hash-2",
            Vec::new(),
            Vec::new(),
        );
        store
            .save(&graph, &[new_facts], &diags)
            .expect("re-seed store");
        assert!(!store
            .ensure_extractor_version("1")
            .expect("matching ensure_extractor_version"));
        assert_eq!(
            store.load_all_file_facts().expect("facts preserved").len(),
            1
        );
        assert_eq!(store.load_graph().expect("graph preserved").node_count(), 1);
        assert_eq!(store.load_diagnostics().expect("diags preserved").len(), 1);

        // Mismatched version invalidates cache again while keeping schema_version untouched.
        assert!(store
            .ensure_extractor_version("2")
            .expect("bumped ensure_extractor_version"));
        assert!(store
            .load_all_file_facts()
            .expect("facts cleared")
            .is_empty());
        assert_eq!(store.load_graph().expect("graph cleared").node_count(), 0);
        assert!(store.load_diagnostics().expect("diags cleared").is_empty());

        let stored_extractor_version: String = store
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'extractor_version'",
                [],
                |row| row.get(0),
            )
            .expect("query extractor_version");
        assert_eq!(stored_extractor_version, "2");

        let schema_version_after: String = store
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("query schema_version after bump");
        assert_eq!(schema_version_after, SCHEMA_VERSION);
    }

    #[test]
    fn wal_allows_concurrent_reader_snapshot_during_uncommitted_write() {
        use std::sync::mpsc;
        use std::thread;

        let temp = TempDir::new("wal-concurrency");
        let db_path = temp.path.join("graph.db");

        let mut initial_graph = ArchGraph::new();
        initial_graph.add_node(make_node("v1:A", "A", Layer::Controller, "app/A.php"));
        initial_graph.add_node(make_node("v1:B", "B", Layer::Service, "app/B.php"));
        initial_graph.add_edge(Edge {
            from: "v1:A".to_string(),
            to: "v1:B".to_string(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: Some("app/A.php".to_string()),
            line: Some(10),
        });

        let mut writer_store = GraphStore::open(&db_path).expect("open writer store");
        writer_store
            .save(&initial_graph, &[], &[])
            .expect("seed v1");

        let reader_store = GraphStore::open(&db_path).expect("open reader store");

        let mut v2_graph = ArchGraph::new();
        v2_graph.add_node(make_node("v2:X", "X", Layer::Action, "app/X.php"));

        let (tx_locked, rx_locked) = mpsc::channel();
        let (tx_commit, rx_commit) = mpsc::channel();

        let writer_handle = thread::spawn(move || -> Result<(), StoreError> {
            let tx = writer_store
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            replace_materialized(&tx, &v2_graph, &[])?;
            tx_locked.send(()).expect("signal write lock held");
            rx_commit.recv().expect("wait for reader snapshot");
            tx.commit()?;
            Ok(())
        });

        rx_locked.recv().expect("wait for writer transaction");

        let snapshot_during_write = reader_store
            .load_graph()
            .expect("WAL read should succeed while writer holds write transaction");
        assert_eq!(snapshot_during_write.node_count(), 2);
        assert!(snapshot_during_write.node("v1:A").is_some());
        assert!(snapshot_during_write.node("v1:B").is_some());
        assert!(snapshot_during_write.node("v2:X").is_none());
        assert_eq!(snapshot_during_write.edge_count(), 1);

        tx_commit.send(()).expect("allow writer commit");
        writer_handle
            .join()
            .expect("writer thread panicked")
            .expect("writer commit failed");

        let snapshot_after_commit = reader_store.load_graph().expect("read committed v2 graph");
        assert_eq!(snapshot_after_commit.node_count(), 1);
        assert!(snapshot_after_commit.node("v2:X").is_some());
        assert!(snapshot_after_commit.node("v1:A").is_none());
        assert_eq!(snapshot_after_commit.edge_count(), 0);
    }

    #[test]
    fn open_migrates_stale_v1_cache_without_symbols_column() {
        let temp = TempDir::new("migrate-v1");
        let db_path = temp.path.join("graph.db");

        {
            let conn = Connection::open(&db_path).expect("create legacy v1 db");
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta (key, value) VALUES ('schema_version', '1');
                 CREATE TABLE file_facts (
                     adapter TEXT NOT NULL,
                     relative_path TEXT NOT NULL,
                     content_hash TEXT NOT NULL,
                     facts_json TEXT NOT NULL,
                     updated_at INTEGER NOT NULL,
                     PRIMARY KEY (adapter, relative_path)
                 );
                 INSERT INTO file_facts VALUES ('laravel', 'app/Old.php', 'h1', '{}', 0);
                 CREATE TABLE nodes (
                     id TEXT PRIMARY KEY,
                     label TEXT NOT NULL,
                     layer TEXT NOT NULL,
                     domain TEXT,
                     file TEXT,
                     line INTEGER,
                     signals_json TEXT NOT NULL
                 );
                 INSERT INTO nodes VALUES ('class:Old', 'Old', 'service', NULL, 'app/Old.php', 1, '{}');
                 CREATE TABLE edges (
                     from_id TEXT NOT NULL,
                     to_id TEXT NOT NULL,
                     kind TEXT NOT NULL,
                     confidence TEXT NOT NULL,
                     label TEXT,
                     from_method TEXT,
                     file TEXT,
                     line INTEGER
                 );
                 CREATE TABLE diagnostics (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     severity TEXT NOT NULL,
                     adapter TEXT NOT NULL,
                     path TEXT,
                     message TEXT NOT NULL
                 );",
            )
            .expect("seed v1 schema");
        }

        let mut store = GraphStore::open(&db_path).expect("open should migrate v1 cache");
        let version: String = store
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("query migrated schema_version");
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(SCHEMA_VERSION, "2");
        assert!(store
            .load_all_file_facts()
            .expect("facts cleared")
            .is_empty());
        assert_eq!(store.load_graph().expect("nodes cleared").node_count(), 0);

        let mut node = make_node("class:New", "New", Layer::Service, "app/New.php");
        node.symbols.push(crate::Symbol {
            name: "New".into(),
            kind: crate::SymbolKind::Class,
            visibility: crate::SymbolVisibility::Public,
            signature: Some("class New".into()),
            line: 3,
        });
        let mut graph = ArchGraph::new();
        graph.add_node(node.clone());
        store
            .save(&graph, &[], &[])
            .expect("save v2 graph with symbols");

        let loaded = store.load_graph().expect("load v2 graph with symbols");
        assert_eq!(
            loaded.node("class:New").expect("loaded node").symbols,
            node.symbols
        );
    }
}
