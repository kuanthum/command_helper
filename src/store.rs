use std::{collections::BTreeMap, env, fs, path::PathBuf, time::Duration};

use anyhow::{Context, Result, ensure};
use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    execution::ConsoleMode,
    template::{Entry, Resolved},
};

pub struct Store(Connection);
pub const LIBRARY_PROJECT: &str = "Biblioteca personal";
const DEFAULT_LIBRARY_COLLECTIONS: [&str; 3] = ["PostgreSQL", "Linux", "Windows"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Preset {
    pub cwd: Option<String>,
    pub values: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console_mode: Option<ConsoleMode>,
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    #[test]
    fn console_preferences_round_trip_and_support_existing_presets() -> Result<()> {
        let old: Preset = serde_json::from_str(r#"{"cwd":null,"values":{"flag":"on"}}"#)?;
        assert_eq!(old.console_mode, None);
        assert_eq!(old.values["flag"], "on");
        for mode in [
            ConsoleMode::Interactive,
            ConsoleMode::Close,
            ConsoleMode::Pause,
            ConsoleMode::Reuse,
        ] {
            let preset = Preset {
                console_mode: Some(mode),
                ..old.clone()
            };
            let restored: Preset = serde_json::from_str(&serde_json::to_string(&preset)?)?;
            assert_eq!(restored.console_mode, Some(mode));
            assert_eq!(restored.values, old.values);
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct Run {
    pub id: i64,
    pub entry_id: String,
    pub project: String,
    pub category: String,
    pub title: String,
    pub resolved: Resolved,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub status: String,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
}

pub fn data_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os("COMMAND_HELPER_DB") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_absolute(),
            "COMMAND_HELPER_DB debe ser una ruta absoluta"
        );
        return Ok(path);
    }
    let data = env::var_os(if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    })
    .context("No se encontró el directorio de datos del usuario")?;
    Ok(PathBuf::from(data)
        .join("CommandHelper")
        .join("catalog.sqlite3"))
}

impl Store {
    pub fn open() -> Result<Self> {
        let path = data_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path)
            .with_context(|| format!("No se pudo abrir {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS entries (
                id TEXT PRIMARY KEY, project TEXT NOT NULL, category TEXT NOT NULL,
                title TEXT NOT NULL, data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS entries_project ON entries(project, category, title);
            CREATE TABLE IF NOT EXISTS captured (
                fingerprint TEXT PRIMARY KEY, entry_id TEXT NOT NULL REFERENCES entries(id)
            );
            CREATE TABLE IF NOT EXISTS runs (
                id INTEGER PRIMARY KEY, entry_id TEXT NOT NULL, project TEXT NOT NULL,
                category TEXT NOT NULL, title TEXT NOT NULL, resolved TEXT NOT NULL,
                started_at TEXT NOT NULL, finished_at TEXT, status TEXT NOT NULL,
                exit_code INTEGER, error TEXT
            );
            CREATE TABLE IF NOT EXISTS presets (entry_id TEXT PRIMARY KEY, data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS project_roots (project TEXT PRIMARY KEY, path TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS custom_categories (name TEXT PRIMARY KEY, members TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS library_collections (name TEXT PRIMARY KEY COLLATE NOCASE);
            CREATE TABLE IF NOT EXISTS card_orders (scope TEXT PRIMARY KEY, entries TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS card_colors (entry_id TEXT PRIMARY KEY, color TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS category_descriptions (
                entry_id TEXT NOT NULL, category TEXT NOT NULL, custom INTEGER NOT NULL,
                description TEXT NOT NULL, PRIMARY KEY (entry_id, category, custom)
            );
            CREATE TABLE IF NOT EXISTS console_queue (
                run_id INTEGER PRIMARY KEY, session INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS console_queue_session ON console_queue(session, run_id);",
        )?;
        Ok(Self(conn))
    }

    pub fn change_version(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }

    pub fn queue_console_run(&self, session: i64, run_id: i64) -> Result<()> {
        self.0.execute(
            "INSERT INTO console_queue VALUES (?1, ?2)",
            params![run_id, session],
        )?;
        Ok(())
    }

    pub fn next_console_run(&self, session: i64) -> Result<Option<i64>> {
        Ok(self
            .0
            .query_row(
                "SELECT q.run_id FROM console_queue q JOIN runs r ON r.id = q.run_id
             WHERE q.session = ?1 AND r.status = 'pending' ORDER BY q.run_id LIMIT 1",
                [session],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn clear_console_run(&self, run_id: i64) -> Result<()> {
        self.0
            .execute("DELETE FROM console_queue WHERE run_id = ?1", [run_id])?;
        Ok(())
    }

    pub fn library_collections(&self) -> Result<Vec<String>> {
        let mut collections = DEFAULT_LIBRARY_COLLECTIONS.map(str::to_owned).to_vec();
        let mut query = self
            .0
            .prepare("SELECT name FROM library_collections ORDER BY name COLLATE NOCASE")?;
        let rows = query.query_map([], |row| row.get(0))?;
        for name in rows {
            collections.push(name?);
        }
        Ok(collections)
    }

    pub fn create_library_collection(&self, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && !name.contains('\0'),
            "Ingresá un nombre de colección válido"
        );
        ensure!(
            !self
                .library_collections()?
                .iter()
                .any(|existing| existing.to_lowercase() == name.to_lowercase()),
            "Ya existe una colección con ese nombre"
        );
        self.0
            .execute("INSERT INTO library_collections (name) VALUES (?1)", [name])?;
        Ok(())
    }

    pub fn add_library_entry(&mut self, entry: &Entry, preset: &Preset) -> Result<()> {
        let tx = self.0.transaction()?;
        write_entry(&tx, entry, false)?;
        if tx.changes() != 0 {
            tx.execute(
                "INSERT INTO presets VALUES (?1, ?2)",
                params![entry.id, serde_json::to_string(preset)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn put(&self, entry: &Entry) -> Result<()> {
        write_entry(&self.0, entry, true)
    }

    pub fn import(&mut self, entries: &[Entry]) -> Result<usize> {
        let tx = self.0.transaction()?;
        let mut inserted = 0;
        for entry in entries {
            write_entry(&tx, entry, false)?;
            inserted += tx.changes() as usize;
        }
        tx.commit()?;
        Ok(inserted)
    }

    pub fn get(&self, id: &str) -> Result<Entry> {
        get_entry(&self.0, id)
    }

    pub fn project_roots(&self) -> Result<Vec<(String, String)>> {
        let mut query = self.0.prepare("SELECT project, path FROM project_roots")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn category_description(
        &self,
        id: &str,
        category: &str,
        custom: bool,
    ) -> Result<Option<String>> {
        Ok(self.0.query_row(
            "SELECT description FROM category_descriptions WHERE entry_id = ?1 AND category = ?2 AND custom = ?3",
            params![id, category, custom], |row| row.get(0),
        ).optional()?)
    }

    pub fn save_category_description(
        &self,
        id: &str,
        category: &str,
        custom: bool,
        description: &str,
    ) -> Result<()> {
        self.0.execute(
            "INSERT INTO category_descriptions VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(entry_id, category, custom) DO UPDATE SET description = excluded.description",
            params![id, category, custom, description],
        )?;
        Ok(())
    }

    pub fn custom_categories(&self) -> Result<std::collections::BTreeMap<String, Vec<String>>> {
        let mut query = self
            .0
            .prepare("SELECT name, members FROM custom_categories")?;
        let rows = query.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (name, members) = row?;
            Ok((name, serde_json::from_str(&members)?))
        })
        .collect()
    }

    pub fn save_category(&self, name: &str, members: &[String]) -> Result<()> {
        self.0.execute(
            "INSERT INTO custom_categories VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET members = excluded.members",
            params![name, serde_json::to_string(members)?],
        )?;
        Ok(())
    }

    pub fn card_order(&self, scope: &str) -> Result<Vec<String>> {
        let entries: Option<String> = self
            .0
            .query_row(
                "SELECT entries FROM card_orders WHERE scope = ?1",
                [scope],
                |row| row.get(0),
            )
            .optional()?;
        Ok(entries
            .map(|value| serde_json::from_str(&value))
            .transpose()?
            .unwrap_or_default())
    }

    pub fn card_colors(&self) -> Result<BTreeMap<String, String>> {
        let mut query = self.0.prepare("SELECT entry_id, color FROM card_colors")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_card_color(&self, entry_id: &str, color: Option<&str>) -> Result<()> {
        if let Some(color) = color {
            self.0.execute(
                "INSERT INTO card_colors VALUES (?1, ?2)
                 ON CONFLICT(entry_id) DO UPDATE SET color = excluded.color",
                params![entry_id, color],
            )?;
        } else {
            self.0
                .execute("DELETE FROM card_colors WHERE entry_id = ?1", [entry_id])?;
        }
        Ok(())
    }

    pub fn save_card_order(&self, scope: &str, entries: &[String]) -> Result<()> {
        self.0.execute(
            "INSERT INTO card_orders VALUES (?1, ?2) ON CONFLICT(scope) DO UPDATE SET entries = excluded.entries",
            params![scope, serde_json::to_string(entries)?],
        )?;
        Ok(())
    }

    pub fn register_project(&self, name: &str, path: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO project_roots (project, path) VALUES (?1, ?2)
             ON CONFLICT(project) DO UPDATE SET path = excluded.path",
            params![name, path],
        )?;
        Ok(())
    }

    pub fn unregister_project(&self, name: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM project_roots WHERE project = ?1", [name])?;
        Ok(())
    }

    pub fn preset(&self, entry: &Entry) -> Result<Preset> {
        let data: Option<String> = self
            .0
            .query_row(
                "SELECT data FROM presets WHERE entry_id = ?1",
                [&entry.id],
                |row| row.get(0),
            )
            .optional()?;
        let mut preset = data
            .map(|data| serde_json::from_str::<Preset>(&data))
            .transpose()?
            .unwrap_or_default();
        preset
            .values
            .retain(|name, _| entry.variables.contains_key(name));
        if entry.project != LIBRARY_PROJECT && entry.variables.contains_key("project_root") {
            let root: Option<String> = self
                .0
                .query_row(
                    "SELECT path FROM project_roots WHERE project = ?1",
                    [&entry.project],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(root) = root {
                preset.values.insert("project_root".into(), root);
            }
        }
        Ok(preset)
    }

    pub fn save_preset(&mut self, entry: &Entry, preset: &Preset) -> Result<()> {
        let tx = self.0.transaction()?;
        let mut preset = preset.clone();
        if entry.project != LIBRARY_PROJECT
            && entry.variables.contains_key("project_root")
            && let Some(root) = preset.values.remove("project_root")
        {
            tx.execute(
                "INSERT INTO project_roots VALUES (?1, ?2) ON CONFLICT(project) DO UPDATE SET path = excluded.path",
                params![entry.project, root],
            )?;
        }
        tx.execute(
            "INSERT INTO presets VALUES (?1, ?2) ON CONFLICT(entry_id) DO UPDATE SET data = excluded.data",
            params![entry.id, serde_json::to_string(&preset)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn entries(&self) -> Result<Vec<Entry>> {
        let mut query = self.0.prepare(
            "SELECT data FROM entries ORDER BY project COLLATE NOCASE,
                category COLLATE NOCASE, title COLLATE NOCASE, id",
        )?;
        let rows = query.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }

    pub fn remember(&mut self, mut candidate: Entry) -> Result<Entry> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if candidate.id.is_empty() {
            let fingerprint = serde_json::to_string(&(
                &candidate.project,
                candidate.shell,
                &candidate.cwd,
                &candidate.command,
            ))?;
            let existing: Option<String> = tx
                .query_row(
                    "SELECT entry_id FROM captured WHERE fingerprint = ?1",
                    [&fingerprint],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                let match_entry = get_entry(&tx, &id)?;
                if match_entry.project == candidate.project {
                    tx.commit()?;
                    return Ok(match_entry);
                }
                tx.execute(
                    "DELETE FROM captured WHERE fingerprint = ?1",
                    [&fingerprint],
                )?;
            }
            candidate.id = Uuid::new_v4().to_string();
            write_entry(&tx, &candidate, false)?;
            tx.execute(
                "INSERT INTO captured (fingerprint, entry_id) VALUES (?1, ?2)",
                params![fingerprint, candidate.id],
            )?;
        } else {
            candidate.validate()?;
            write_entry(&tx, &candidate, false)?;
            let existing = get_entry(&tx, &candidate.id)?;
            ensure!(
                existing.project == candidate.project,
                "El ID ya pertenece al proyecto {}",
                existing.project
            );
            candidate = existing;
        }
        tx.commit()?;
        Ok(candidate)
    }

    pub fn start(&self, entry: &Entry, resolved: &Resolved, pending: bool) -> Result<i64> {
        self.0.execute(
            "INSERT INTO runs (entry_id, project, category, title, resolved, started_at, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.id,
                entry.project,
                entry.category,
                entry.title,
                serde_json::to_string(resolved)?,
                now(),
                if pending { "pending" } else { "running" }
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn record(&self, entry: &Entry, resolved: &Resolved, code: Option<i32>) -> Result<i64> {
        let time = now();
        self.0.execute(
            "INSERT INTO runs
                (entry_id, project, category, title, resolved, started_at, finished_at, status, exit_code)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)",
            params![
                entry.id, entry.project, entry.category, entry.title, serde_json::to_string(resolved)?,
                time, code.map_or("recorded", outcome), code,
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn claim(&self, id: i64) -> Result<Run> {
        ensure!(
            self.0.execute(
                "UPDATE runs SET status = 'running' WHERE id = ?1 AND status = 'pending'",
                [id]
            )? == 1,
            "La ejecución {id} ya se inició o no existe"
        );
        Ok(self.0.query_row(
            &format!("SELECT {RUN_COLUMNS} FROM runs WHERE id = ?1"),
            [id],
            decode_run,
        )?)
    }

    pub fn finish(&self, id: i64, code: Option<i32>, error: Option<&str>) -> Result<()> {
        let status = code.map_or("error", outcome);
        ensure!(
            self.0.execute(
                "UPDATE runs SET status = ?1, exit_code = ?2, error = ?3, finished_at = ?4
                 WHERE id = ?5 AND status IN ('running', 'pending')",
                params![status, code, error, now(), id],
            )? == 1,
            "No se pudo cerrar la ejecución {id}"
        );
        Ok(())
    }

    pub fn history(&self, limit: usize, project: Option<&str>) -> Result<Vec<Run>> {
        let mut query = self.0.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM runs WHERE (?1 IS NULL OR project = ?1) ORDER BY id DESC LIMIT ?2"
        ))?;
        let rows = query.query_map(params![project, limit as i64], decode_run)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn get_entry(conn: &Connection, id: &str) -> Result<Entry> {
    let data: Option<String> = conn
        .query_row("SELECT data FROM entries WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(serde_json::from_str(
        &data.with_context(|| format!("No existe el comando {id}"))?,
    )?)
}

fn write_entry(conn: &Connection, entry: &Entry, replace: bool) -> Result<()> {
    entry.validate()?;
    let suffix = if replace {
        "DO UPDATE SET project = excluded.project, category = excluded.category,
            title = excluded.title, data = excluded.data"
    } else {
        "DO NOTHING"
    };
    conn.execute(
        &format!(
            "INSERT INTO entries (id, project, category, title, data) VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT (id) {suffix}"
        ),
        params![
            entry.id,
            entry.project,
            entry.category,
            entry.title,
            serde_json::to_string(entry)?
        ],
    )?;
    Ok(())
}

const RUN_COLUMNS: &str = "id, entry_id, project, category, title, resolved, started_at,
    finished_at, status, exit_code, error";

fn decode_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let resolved: String = row.get(5)?;
    let resolved = serde_json::from_str(&resolved).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(Run {
        id: row.get(0)?,
        entry_id: row.get(1)?,
        project: row.get(2)?,
        category: row.get(3)?,
        title: row.get(4)?,
        resolved,
        started_at: row.get(6)?,
        finished_at: row.get(7)?,
        status: row.get(8)?,
        exit_code: row.get(9)?,
        error: row.get(10)?,
    })
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn outcome(code: i32) -> &'static str {
    if code == 0 { "success" } else { "failed" }
}
