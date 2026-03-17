use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub repo_id: String,
    pub branch: String,
    pub prompt: String,
    pub summary: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Task {
    pub fn new(repo_id: String, branch: String, prompt: String, summary: String) -> Self {
        let now = Utc::now();
        Task {
            id: Uuid::new_v4().to_string(),
            repo_id,
            branch,
            prompt,
            summary,
            created_at: now,
            updated_at: now,
        }
    }

    fn from_row(row: &Row) -> rusqlite::Result<Task> {
        let created_at_str: String = row.get("created_at")?;
        let updated_at_str: String = row.get("updated_at")?;

        let created_at = DateTime::parse_from_rfc3339(&created_at_str)
            .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))?
            .with_timezone(&Utc);

        let updated_at = DateTime::parse_from_rfc3339(&updated_at_str)
            .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))?
            .with_timezone(&Utc);

        Ok(Task {
            id: row.get("id")?,
            repo_id: row.get("repo_id")?,
            branch: row.get("branch")?,
            prompt: row.get("prompt")?,
            summary: row.get("summary")?,
            created_at,
            updated_at,
        })
    }
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn new() -> Result<Self> {
        let db_path = Self::get_db_path()?;
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(db_path)?;
        let db = Database { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn get_db_path() -> Result<PathBuf> {
        let home_dir = dirs::home_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not determine home directory"))?;
        Ok(home_dir.join(".keg").join("tasks.db"))
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                repo_id TEXT NOT NULL,
                branch TEXT NOT NULL,
                prompt TEXT NOT NULL,
                summary TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            [],
        )?;

        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_tasks_repo_id ON tasks(repo_id)",
            [],
        )?;

        Ok(())
    }

    pub fn save_task(&self, task: &Task) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;

        tx.execute(
            "INSERT OR REPLACE INTO tasks
             (id, repo_id, branch, prompt, summary, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                task.id,
                task.repo_id,
                task.branch,
                task.prompt,
                task.summary,
                task.created_at.to_rfc3339(),
                task.updated_at.to_rfc3339()
            ],
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn get_tasks_for_repo(&self, repo_id: &str) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, repo_id, branch, prompt, summary, created_at, updated_at
             FROM tasks
             WHERE repo_id = ?1
             ORDER BY updated_at DESC"
        )?;

        let task_iter = stmt.query_map([repo_id], Task::from_row)?;
        let mut tasks = Vec::new();

        for task in task_iter {
            tasks.push(task?);
        }

        Ok(tasks)
    }

    pub fn get_task_by_id(&self, id: &str) -> Result<Option<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, repo_id, branch, prompt, summary, created_at, updated_at
             FROM tasks
             WHERE id = ?1"
        )?;

        let mut rows = stmt.query_map([id], Task::from_row)?;

        if let Some(row) = rows.next() {
            Ok(Some(row?))
        } else {
            Ok(None)
        }
    }

    pub fn update_task(&self, task: &Task) -> Result<()> {
        let updated_task = Task {
            updated_at: Utc::now(),
            ..task.clone()
        };
        self.save_task(&updated_task)
    }
}