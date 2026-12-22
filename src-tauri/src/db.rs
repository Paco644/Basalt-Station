//! Local SQLite cache (`<repo>/studio.db`, gitignored) so Hugging Face
//! lookups are not repeated on every view open. Two tables:
//!
//! - `hf_cache` — generic JSON cache keyed by (kind, key) with a fetch
//!   timestamp: search results, model details, author avatars, device info.
//! - `installed_models` — one row per pack in `models/`, with its HF match,
//!   stats and description, refreshed only when the local file changed or
//!   the row is stale.
//! - `meta` — schema version / app version bookkeeping.
//!
//! Connections are opened per call (cheap with the bundled SQLite); every
//! caller is a command handler, never hot-path code.

use crate::presets;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA_VERSION: i64 = 4;

static INITIALIZED_DATABASES: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn initialized_databases() -> &'static Mutex<HashSet<PathBuf>> {
    INITIALIZED_DATABASES.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn db_path() -> PathBuf {
    presets::repo_root().join("studio.db")
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Open (creating on first use) and migrate the database.
pub fn open() -> rusqlite::Result<Connection> {
    let path = db_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    }
    let conn = Connection::open(&path)?;
    conn.busy_timeout(std::time::Duration::from_millis(2000))?;
    let mut initialized = initialized_databases()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if initialized.contains(&path) {
        update_app_version(&conn)?;
    } else {
        init(&conn)?;
        initialized.insert(path.clone());
    }
    drop(initialized);
    Ok(conn)
}

fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS hf_cache (
            kind TEXT NOT NULL,
            key TEXT NOT NULL,
            json TEXT NOT NULL,
            fetched_at INTEGER NOT NULL,
            PRIMARY KEY (kind, key)
        );
        CREATE TABLE IF NOT EXISTS installed_models (
            file TEXT PRIMARY KEY,
            arch TEXT,
            vision INTEGER NOT NULL,
            size_bytes INTEGER NOT NULL,
            modified_unix INTEGER NOT NULL,
            hf_repo TEXT,
            hf_size INTEGER,
            downloads INTEGER NOT NULL DEFAULT 0,
            likes INTEGER NOT NULL DEFAULT 0,
            last_modified TEXT,
            description TEXT NOT NULL DEFAULT '',
            update_available INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS engine_installs (
            variant TEXT PRIMARY KEY,
            version TEXT NOT NULL,
            repository TEXT NOT NULL DEFAULT '',
            environment TEXT NOT NULL DEFAULT '',
            asset TEXT NOT NULL DEFAULT '',
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS stats_snapshots (
            ts INTEGER PRIMARY KEY,
            decode_delta INTEGER NOT NULL DEFAULT 0,
            requests INTEGER NOT NULL DEFAULT 0,
            decode_tokens INTEGER NOT NULL DEFAULT 0,
            prefill_tokens INTEGER NOT NULL DEFAULT 0,
            decode_tok_s REAL,
            prefill_tok_s REAL,
            gpu_util INTEGER,
            gpu_temp INTEGER,
            gpu_mem_used INTEGER,
            ram_used INTEGER,
            cpu_pct REAL
        );
        DROP TABLE IF EXISTS benchmark_runs;",
    )?;
    // Pre-delta databases: add the column (defaults 0 for old rows).
    let has_delta: bool = {
        let mut stmt = conn.prepare("PRAGMA table_info(stats_snapshots)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        let columns = rows.filter_map(Result::ok).collect::<Vec<_>>();
        columns.iter().any(|column| column == "decode_delta")
    };
    if !has_delta {
        conn.execute(
            "ALTER TABLE stats_snapshots ADD COLUMN decode_delta INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < SCHEMA_VERSION {
        conn.execute(&format!("PRAGMA user_version = {SCHEMA_VERSION}"), [])?;
    }
    update_app_version(conn)?;
    Ok(())
}

fn update_app_version(conn: &Connection) -> rusqlite::Result<()> {
    let app_version = env!("CARGO_PKG_VERSION");
    if meta_get(conn, "app_version").as_deref() != Some(app_version) {
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('app_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![app_version],
        )?;
    }
    Ok(())
}

pub fn meta_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
        r.get(0)
    })
    .ok()
}

pub fn meta_set(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct EngineInstallRecord {
    pub variant: String,
    pub version: String,
    pub repository: String,
    pub environment: String,
    pub asset: String,
    pub updated_at: u64,
}

pub fn engine_install_upsert(
    conn: &Connection,
    variant: &str,
    version: &str,
    repository: &str,
    environment: &str,
    asset: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO engine_installs
            (variant, version, repository, environment, asset, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(variant) DO UPDATE SET
            version = excluded.version, repository = excluded.repository,
            environment = excluded.environment, asset = excluded.asset,
            updated_at = excluded.updated_at",
        params![variant, version, repository, environment, asset, now_unix()],
    )?;
    Ok(())
}

pub fn engine_install_get(conn: &Connection, variant: &str) -> Option<EngineInstallRecord> {
    conn.query_row(
        "SELECT variant, version, repository, environment, asset, updated_at
         FROM engine_installs WHERE variant = ?1",
        params![variant],
        |row| {
            Ok(EngineInstallRecord {
                variant: row.get(0)?,
                version: row.get(1)?,
                repository: row.get(2)?,
                environment: row.get(3)?,
                asset: row.get(4)?,
                updated_at: row.get(5)?,
            })
        },
    )
    .ok()
}

pub fn engine_installs(conn: &Connection) -> rusqlite::Result<Vec<EngineInstallRecord>> {
    let mut statement = conn.prepare(
        "SELECT variant, version, repository, environment, asset, updated_at
         FROM engine_installs ORDER BY variant",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(EngineInstallRecord {
            variant: row.get(0)?,
            version: row.get(1)?,
            repository: row.get(2)?,
            environment: row.get(3)?,
            asset: row.get(4)?,
            updated_at: row.get(5)?,
        })
    })?;
    rows.collect()
}

/// Cached JSON for (kind, key) if present and younger than `max_age_secs`.
pub fn cache_get(
    conn: &Connection,
    kind: &str,
    key: &str,
    max_age_secs: u64,
) -> Option<serde_json::Value> {
    let row: Option<(String, u64)> = conn
        .query_row(
            "SELECT json, fetched_at FROM hf_cache WHERE kind = ?1 AND key = ?2",
            params![kind, key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let (json, fetched_at) = row?;
    if now_unix().saturating_sub(fetched_at) > max_age_secs {
        return None;
    }
    serde_json::from_str(&json).ok()
}

pub fn cache_put(
    conn: &Connection,
    kind: &str,
    key: &str,
    value: &serde_json::Value,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO hf_cache (kind, key, json, fetched_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(kind, key) DO UPDATE SET json = excluded.json, fetched_at = excluded.fetched_at",
        params![kind, key, value.to_string(), now_unix()],
    )?;
    Ok(())
}

/// Cache writes are best effort; log failures instead of dropping them silently.
pub fn cache_put_best_effort(conn: &Connection, kind: &str, key: &str, value: &serde_json::Value) {
    if let Err(error) = cache_put(conn, kind, key, value) {
        eprintln!("could not write Hugging Face cache: {error}");
    }
}

#[derive(Debug, Clone)]
pub struct InstalledRow {
    pub file: String,
    pub arch: Option<String>,
    pub vision: bool,
    pub size_bytes: u64,
    pub modified_unix: u64,
    pub hf_repo: Option<String>,
    pub hf_size: Option<u64>,
    pub downloads: u64,
    pub likes: u64,
    pub last_modified: Option<String>,
    pub description: String,
    pub update_available: bool,
    pub updated_at: u64,
}

pub fn installed_get(conn: &Connection, file: &str) -> Option<InstalledRow> {
    conn.query_row(
        "SELECT file, arch, vision, size_bytes, modified_unix, hf_repo, hf_size,
                downloads, likes, last_modified, description, update_available, updated_at
         FROM installed_models WHERE file = ?1",
        params![file],
        |r| {
            Ok(InstalledRow {
                file: r.get(0)?,
                arch: r.get(1)?,
                vision: r.get::<_, i64>(2)? != 0,
                size_bytes: r.get(3)?,
                modified_unix: r.get(4)?,
                hf_repo: r.get(5)?,
                hf_size: r.get(6)?,
                downloads: r.get(7)?,
                likes: r.get(8)?,
                last_modified: r.get(9)?,
                description: r.get(10)?,
                update_available: r.get::<_, i64>(11)? != 0,
                updated_at: r.get(12)?,
            })
        },
    )
    .ok()
}

pub fn installed_upsert(conn: &Connection, row: &InstalledRow) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO installed_models
            (file, arch, vision, size_bytes, modified_unix, hf_repo, hf_size,
             downloads, likes, last_modified, description, update_available, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(file) DO UPDATE SET
            arch = excluded.arch, vision = excluded.vision,
            size_bytes = excluded.size_bytes, modified_unix = excluded.modified_unix,
            hf_repo = excluded.hf_repo, hf_size = excluded.hf_size,
            downloads = excluded.downloads, likes = excluded.likes,
            last_modified = excluded.last_modified, description = excluded.description,
            update_available = excluded.update_available, updated_at = excluded.updated_at",
        params![
            row.file,
            row.arch,
            row.vision as i64,
            row.size_bytes,
            row.modified_unix,
            row.hf_repo,
            row.hf_size,
            row.downloads,
            row.likes,
            row.last_modified,
            row.description,
            row.update_available as i64,
            row.updated_at,
        ],
    )?;
    Ok(())
}

/// Insert a telemetry snapshot unless one was recorded <10 s ago
/// (dashboard_stats is polled every 3 s; keep ~10 s resolution).
pub fn snapshot_insert(conn: &Connection, row: &StatsSnapshot) -> rusqlite::Result<()> {
    let last: Option<(u64, u64)> = conn
        .query_row(
            "SELECT ts, decode_tokens FROM stats_snapshots ORDER BY ts DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    if let Some((t, _)) = last {
        if now_unix().saturating_sub(t) < 5 {
            return Ok(());
        }
    }
    // Persist the increment since the previous snapshot, not just the
    // cumulative counter: the counter resets when the server restarts,
    // so a last-minus-previous calculation collapses to 0 on
    // restart days and loses earlier tokens. On reset, the current
    // counter value is itself the increment since the restart.
    let delta: u64 = match last {
        None => row.decode_tokens,
        Some((_, prev)) if row.decode_tokens >= prev => row.decode_tokens - prev,
        Some(_) => row.decode_tokens,
    };
    conn.execute(
        "INSERT OR REPLACE INTO stats_snapshots
            (ts, decode_delta, requests, decode_tokens, prefill_tokens, decode_tok_s, prefill_tok_s,
             gpu_util, gpu_temp, gpu_mem_used, ram_used, cpu_pct)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            row.ts,
            delta as i64,
            row.requests,
            row.decode_tokens,
            row.prefill_tokens,
            row.decode_tok_s,
            row.prefill_tok_s,
            row.gpu_util,
            row.gpu_temp,
            row.gpu_mem_used,
            row.ram_used,
            row.cpu_pct,
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StatsSnapshot {
    pub ts: u64,
    /// Output tokens generated since the previous snapshot (0 for
    /// rows written before deltas were recorded).
    pub decode_delta: u64,
    pub requests: u64,
    pub decode_tokens: u64,
    pub prefill_tokens: u64,
    pub decode_tok_s: Option<f64>,
    pub prefill_tok_s: Option<f64>,
    pub gpu_util: Option<u64>,
    pub gpu_temp: Option<u64>,
    pub gpu_mem_used: Option<u64>,
    pub ram_used: Option<u64>,
    pub cpu_pct: Option<f64>,
}

/// Delete rows for packs that no longer exist on disk.
pub fn installed_prune(conn: &Connection, keep: &[String]) -> rusqlite::Result<()> {
    let existing: Vec<String> = {
        let mut stmt = conn.prepare("SELECT file FROM installed_models")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut stmt = conn.prepare("DELETE FROM installed_models WHERE file = ?1")?;
    for file in existing {
        if !keep.contains(&file) {
            stmt.execute(params![file])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        conn
    }

    #[test]
    fn cache_roundtrip_and_expiry() {
        let conn = mem_conn();
        assert!(cache_get(&conn, "search", "q", 60).is_none());
        cache_put(&conn, "search", "q", &serde_json::json!([1, 2])).unwrap();
        assert_eq!(
            cache_get(&conn, "search", "q", 60),
            Some(serde_json::json!([1, 2]))
        );
        // Age 0 > max_age 0 is false, but a future fetch time is not tested;
        // expired rows are simulated by rewriting fetched_at directly.
        conn.execute("UPDATE hf_cache SET fetched_at = 1", [])
            .unwrap();
        assert!(cache_get(&conn, "search", "q", 60).is_none());
    }

    #[test]
    fn snapshot_delta_survives_counter_reset() {
        let conn = mem_conn();
        let snap = |tokens: u64| StatsSnapshot {
            ts: now_unix(),
            decode_delta: 0,
            requests: 0,
            decode_tokens: tokens,
            prefill_tokens: 0,
            decode_tok_s: None,
            prefill_tok_s: None,
            gpu_util: None,
            gpu_temp: None,
            gpu_mem_used: None,
            ram_used: None,
            cpu_pct: None,
        };
        snapshot_insert(&conn, &snap(100)).unwrap();
        // Throttle: an immediate second insert is dropped.
        snapshot_insert(&conn, &snap(160)).unwrap();
        conn.execute("UPDATE stats_snapshots SET ts = ts - 10", [])
            .unwrap();
        snapshot_insert(&conn, &snap(160)).unwrap(); // +60
        conn.execute("UPDATE stats_snapshots SET ts = ts - 10", [])
            .unwrap();
        snapshot_insert(&conn, &snap(40)).unwrap(); // server restarted: counter reset, +40 not 0
        let mut stmt = conn
            .prepare("SELECT decode_delta FROM stats_snapshots ORDER BY ts ASC")
            .unwrap();
        let deltas = stmt
            .query_map([], |row| row.get::<_, i64>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(deltas.len(), 3);
        assert_eq!(
            deltas
                .iter()
                .map(|value| (*value).max(0) as u64)
                .sum::<u64>(),
            200
        );
        assert_eq!(deltas[2], 40);
    }

    #[test]
    fn meta_roundtrip() {
        let conn = mem_conn();
        assert!(meta_get(&conn, "missing").is_none());
        meta_set(&conn, "k", "v1").unwrap();
        assert_eq!(meta_get(&conn, "k").as_deref(), Some("v1"));
        meta_set(&conn, "k", "v2").unwrap();
        assert_eq!(meta_get(&conn, "k").as_deref(), Some("v2"));
    }

    #[test]
    fn engine_installs_are_tracked_per_architecture() {
        let conn = mem_conn();
        engine_install_upsert(
            &conn,
            "ampere",
            "v0.10.0-ampere.1",
            "dunkman/Basalt-Ampere",
            "uv_sync",
            "ampere.zip",
        )
        .unwrap();
        engine_install_upsert(
            &conn,
            "blackwell",
            "v0.10.0",
            "jesdga95/basalt",
            "uv_sync",
            "blackwell.zip",
        )
        .unwrap();
        engine_install_upsert(
            &conn,
            "ada",
            "v0.10.0-ada.2",
            "KurrynDev13/Basalt-Ada",
            "uv_sync",
            "ada.zip",
        )
        .unwrap();
        assert_eq!(
            engine_install_get(&conn, "ampere").unwrap().version,
            "v0.10.0-ampere.1"
        );
        assert_eq!(engine_installs(&conn).unwrap().len(), 3);
        engine_install_upsert(
            &conn,
            "ampere",
            "v0.10.0-ampere.2",
            "dunkman/Basalt-Ampere",
            "uv_sync",
            "ampere-2.zip",
        )
        .unwrap();
        assert_eq!(engine_installs(&conn).unwrap().len(), 3);
        assert_eq!(
            engine_install_get(&conn, "ampere").unwrap().version,
            "v0.10.0-ampere.2"
        );
    }

    #[test]
    fn installed_upsert_and_get() {
        let conn = mem_conn();
        let row = InstalledRow {
            file: "a.basalt".into(),
            arch: Some("qwen4exp".into()),
            vision: true,
            size_bytes: 42,
            modified_unix: 100,
            hf_repo: Some("jesdga/a".into()),
            hf_size: Some(42),
            downloads: 7,
            likes: 3,
            last_modified: Some("2026-01-01T00:00:00.000Z".into()),
            description: "hi".into(),
            update_available: false,
            updated_at: 200,
        };
        installed_upsert(&conn, &row).unwrap();
        let got = installed_get(&conn, "a.basalt").expect("row stored");
        assert_eq!(got.hf_repo.as_deref(), Some("jesdga/a"));
        assert!(got.vision);
        assert_eq!(got.size_bytes, 42);
    }
}
