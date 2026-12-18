use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Once};

use anyhow::Context;
use rusqlite::{Connection, OptionalExtension};

use crate::error::AppError;
use crate::llm::EMBEDDING_DIMENSIONS;
use crate::models::DbHealth;

const MIGRATIONS_SQL: &str = include_str!("migrations.sql");

pub const REQUIRED_TABLES: [&str; 14] = [
    "entities",
    "cases",
    "draft_snapshots",
    "case_attachments",
    "pii_vault",
    "kb_laws_chunks",
    "kb_templates",
    "lessons_learned",
    "snippets",
    "app_config",
    "case_documents",
    "case_timeline",
    "graph_nodes",
    "graph_edges",
];

static SQLITE_VEC_INIT: Once = Once::new();

fn register_sqlite_vec() {
    SQLITE_VEC_INIT.call_once(|| unsafe {
        rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    });
}

struct DbInner {
    connection: Mutex<Connection>,
    db_path: PathBuf,
}

#[derive(Clone)]
pub struct DbState {
    inner: Arc<DbInner>,
}

impl DbState {
    pub fn connection(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.inner
            .connection
            .lock()
            .map_err(|_| AppError::LockPoisoned)
    }

    pub fn get_config(&self, key: &str) -> Result<Option<String>, AppError> {
        let connection = self.connection()?;
        let mut statement =
            connection.prepare("SELECT value_json FROM app_config WHERE key = ?1")?;
        let mut rows = statement.query([key])?;
        match rows.next()? {
            Some(row) => Ok(Some(row.get(0)?)),
            None => Ok(None),
        }
    }

    pub fn set_config(&self, key: &str, value_json: &str) -> Result<(), AppError> {
        let connection = self.connection()?;
        connection.execute(
            "INSERT INTO app_config (key, value_json) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            rusqlite::params![key, value_json],
        )?;
        Ok(())
    }

    pub fn delete_config(&self, key: &str) -> Result<(), AppError> {
        let connection = self.connection()?;
        connection.execute("DELETE FROM app_config WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn health(&self) -> Result<DbHealth, AppError> {
        let connection = self.connection()?;
        let mut tables = Vec::with_capacity(REQUIRED_TABLES.len());

        for table in REQUIRED_TABLES {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
                [table],
                |row| row.get(0),
            )?;

            if exists {
                tables.push(table.to_string());
            }
        }

        let sqlite_version: String =
            connection.query_row("SELECT sqlite_version()", [], |row| row.get(0))?;
        let sqlite_vec_version: String =
            connection.query_row("SELECT vec_version()", [], |row| row.get(0))?;
        let table_count = tables.len();

        Ok(DbHealth {
            ok: table_count == REQUIRED_TABLES.len(),
            db_path: self.inner.db_path.to_string_lossy().into_owned(),
            sqlite_version,
            sqlite_vec_version,
            table_count,
            required_table_count: REQUIRED_TABLES.len(),
            tables,
        })
    }
}

fn verify_required_tables(connection: &Connection) -> anyhow::Result<()> {
    for table in REQUIRED_TABLES {
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
                [table],
                |row| row.get(0),
            )
            .with_context(|| format!("failed to inspect table '{table}'"))?;

        anyhow::ensure!(
            exists,
            "required table '{table}' was not created by migrations"
        );
    }

    Ok(())
}

fn ensure_vector_table_dimensions(connection: &Connection) -> anyhow::Result<()> {
    let expected = format!("FLOAT[{}]", EMBEDDING_DIMENSIONS);
    let tables = [("vec_laws", "chunk_id"), ("vec_templates", "template_id")];
    for (table, key_column) in tables {
        let sql: Option<String> = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .optional()
            .with_context(|| format!("failed to inspect vector table '{table}'"))?;
        let Some(sql) = sql else {
            continue;
        };
        if sql.contains(&expected) {
            continue;
        }
        connection
            .execute_batch(&format!(
                "DROP TABLE IF EXISTS {table}; CREATE VIRTUAL TABLE {table} USING vec0({key_column} TEXT PRIMARY KEY, embedding {expected});"
            ))
            .with_context(|| format!("failed to rebuild vector table '{table}' for current embedding dimensions"))?;
    }
    Ok(())
}

pub fn initialize(app_data_dir: &Path) -> Result<DbState, AppError> {
    register_sqlite_vec();

    fs::create_dir_all(app_data_dir)
        .with_context(|| {
            format!(
                "failed to create application data directory '{}'",
                app_data_dir.display()
            )
        })
        .map_err(|error| AppError::Initialization(format!("{error:#}")))?;

    let db_path = app_data_dir.join("app_data.db");
    let connection = Connection::open(&db_path)
        .with_context(|| format!("failed to open SQLite database '{}'", db_path.display()))
        .map_err(|error| AppError::Initialization(format!("{error:#}")))?;

    connection
        .execute_batch("PRAGMA busy_timeout = 5000;")
        .context("failed to configure SQLite busy timeout")
        .map_err(|error| AppError::Initialization(format!("{error:#}")))?;

    connection
        .execute_batch(MIGRATIONS_SQL)
        .context("failed to apply SQLite migrations")
        .map_err(|error| AppError::Initialization(format!("{error:#}")))?;

    verify_required_tables(&connection)
        .map_err(|error| AppError::Initialization(format!("{error:#}")))?;

    ensure_vector_table_dimensions(&connection)
        .map_err(|error| AppError::Initialization(format!("{error:#}")))?;

    Ok(DbState {
        inner: Arc::new(DbInner {
            connection: Mutex::new(connection),
            db_path,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn migrations_create_all_tables_and_load_sqlite_vec() -> anyhow::Result<()> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let temp_dir =
            std::env::temp_dir().join(format!("verdict-desk-db-{}-{nonce}", std::process::id()));

        let state = initialize(&temp_dir)?;
        let health = state.health()?;

        anyhow::ensure!(health.ok, "database health check was not ok");
        anyhow::ensure!(
            health.table_count == REQUIRED_TABLES.len(),
            "expected {} tables, found {}",
            REQUIRED_TABLES.len(),
            health.table_count
        );
        anyhow::ensure!(
            health.sqlite_vec_version.starts_with('v'),
            "unexpected sqlite-vec version: {}",
            health.sqlite_vec_version
        );

        drop(state);
        fs::remove_dir_all(&temp_dir)?;
        Ok(())
    }
}
