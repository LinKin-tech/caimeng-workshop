use crate::external_pack::{ExternalEntry, ExternalPackSource, ExternalPackSummary};
use crate::model::{GlossaryEntry, NewGlossaryEntry};
use anyhow::{Context, Result};
use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct GlossaryStats {
    pub total: usize,
    pub approved: usize,
    pub categories: Vec<(String, usize)>,
}

pub struct Database {
    conn: Connection,
    path: PathBuf,
    data_dir: PathBuf,
}

impl Database {
    pub fn open_default() -> Result<Self> {
        Self::open_in(default_data_dir())
    }

    pub fn open_in(data_dir: impl AsRef<Path>) -> Result<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        fs::create_dir_all(&data_dir)
            .with_context(|| format!("无法创建数据目录 {}", data_dir.display()))?;
        let path = data_dir.join("glossary.sqlite3");
        let conn = Connection::open(&path)
            .with_context(|| format!("无法打开 SQLite 数据库 {}", path.display()))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;\n\
             PRAGMA synchronous = NORMAL;\n\
             PRAGMA foreign_keys = ON;",
        )?;
        let db = Self {
            conn,
            path,
            data_dir,
        };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS glossary (\n\
                id INTEGER PRIMARY KEY AUTOINCREMENT,\n\
                source TEXT NOT NULL,\n\
                target TEXT NOT NULL,\n\
                category TEXT NOT NULL DEFAULT '通用',\n\
                note TEXT NOT NULL DEFAULT '',\n\
                approved INTEGER NOT NULL DEFAULT 1,\n\
                origin TEXT NOT NULL DEFAULT 'manual',\n\
                created_at TEXT NOT NULL,\n\
                updated_at TEXT NOT NULL,\n\
                UNIQUE(source, target)\n\
             );\n\
             CREATE INDEX IF NOT EXISTS idx_glossary_source ON glossary(source COLLATE NOCASE);\n\
             CREATE INDEX IF NOT EXISTS idx_glossary_approved ON glossary(approved);\n\
             CREATE TABLE IF NOT EXISTS settings (\n\
                key TEXT PRIMARY KEY,\n\
                value TEXT NOT NULL,\n\
                updated_at TEXT NOT NULL\n\
             );\n\
             CREATE TABLE IF NOT EXISTS review_history (\n\
                id INTEGER PRIMARY KEY AUTOINCREMENT,\n\
                unit_id TEXT NOT NULL,\n\
                source TEXT NOT NULL,\n\
                old_target TEXT NOT NULL,\n\
                new_target TEXT NOT NULL,\n\
                action TEXT NOT NULL,\n\
                created_at TEXT NOT NULL\n\
             );",
        )?;
        self.conn.execute_batch(
            r#"CREATE TABLE IF NOT EXISTS external_packs (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                kind TEXT NOT NULL,
                license TEXT NOT NULL,
                attribution TEXT NOT NULL,
                release_tag TEXT,
                imported_at TEXT NOT NULL,
                entries INTEGER NOT NULL DEFAULT 0,
                namespaces INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS external_entries (
                namespace TEXT NOT NULL,
                key TEXT NOT NULL,
                source_lang TEXT NOT NULL,
                target TEXT NOT NULL,
                source_text TEXT NOT NULL DEFAULT '',
                pack_id TEXT NOT NULL,
                pack_name TEXT NOT NULL,
                PRIMARY KEY(namespace, key, source_lang)
             );
             CREATE INDEX IF NOT EXISTS idx_external_lookup
                ON external_entries(namespace, key, source_lang);"#,
        )?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn backup_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.data_dir.join("skills")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.data_dir.join("exports")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }

    pub fn load_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(raw) => Ok(Some(
                serde_json::from_str(&raw)
                    .with_context(|| format!("设置 {key} 的 JSON 数据损坏"))?,
            )),
            None => Ok(None),
        }
    }

    pub fn save_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let raw = serde_json::to_string(value)?;
        self.conn.execute(
            "INSERT INTO settings(key, value, updated_at) VALUES (?1, ?2, ?3)\n\
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, raw, now()],
        )?;
        Ok(())
    }

    pub fn list_glossary(&self, query: &str, only_approved: bool) -> Result<Vec<GlossaryEntry>> {
        let q = query.trim();
        let pattern = format!("%{}%", escape_like(q));
        let mut stmt = self.conn.prepare(
            "SELECT id, source, target, category, note, approved, origin, created_at, updated_at\n\
             FROM glossary\n\
             WHERE (?1 = '' OR source LIKE ?2 ESCAPE '\\' COLLATE NOCASE\n\
                    OR target LIKE ?2 ESCAPE '\\' COLLATE NOCASE\n\
                    OR note LIKE ?2 ESCAPE '\\' COLLATE NOCASE\n\
                    OR category LIKE ?2 ESCAPE '\\' COLLATE NOCASE)\n\
               AND (?3 = 0 OR approved = 1)\n\
             ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![q, pattern, only_approved as i64], row_to_entry)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn glossary_for_reuse(&self) -> Result<Vec<GlossaryEntry>> {
        self.list_glossary("", true)
    }

    pub fn upsert_glossary(&self, entry: &NewGlossaryEntry) -> Result<i64> {
        let source = entry.source.trim();
        let target = entry.target.trim();
        if source.is_empty() || target.is_empty() {
            anyhow::bail!("术语的原文和译文都不能为空");
        }
        let ts = now();
        self.conn.execute(
            "INSERT INTO glossary(source, target, category, note, approved, origin, created_at, updated_at)\n\
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)\n\
             ON CONFLICT(source, target) DO UPDATE SET\n\
                category = excluded.category,\n\
                note = CASE WHEN excluded.note = '' THEN glossary.note ELSE excluded.note END,\n\
                approved = excluded.approved,\n\
                origin = CASE WHEN glossary.origin = 'manual' THEN excluded.origin ELSE glossary.origin END,\n\
                updated_at = excluded.updated_at",
            params![
                source,
                target,
                default_if_empty(&entry.category, "通用"),
                entry.note.trim(),
                entry.approved as i64,
                default_if_empty(&entry.origin, "manual"),
                ts
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM glossary WHERE source = ?1 AND target = ?2",
            params![source, target],
            |row| row.get(0),
        )?;
        Ok(id)
    }

    pub fn import_glossary(&mut self, entries: &[NewGlossaryEntry]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let ts = now();
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO glossary(source, target, category, note, approved, origin, created_at, updated_at)\n\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)\n\
                 ON CONFLICT(source, target) DO UPDATE SET\n\
                    category = excluded.category,\n\
                    note = CASE WHEN excluded.note = '' THEN glossary.note ELSE excluded.note END,\n\
                    approved = excluded.approved,\n\
                    origin = excluded.origin,\n\
                    updated_at = excluded.updated_at",
            )?;
            for entry in entries {
                let source = entry.source.trim();
                let target = entry.target.trim();
                if source.is_empty() || target.is_empty() {
                    continue;
                }
                stmt.execute(params![
                    source,
                    target,
                    default_if_empty(&entry.category, "通用"),
                    entry.note.trim(),
                    entry.approved as i64,
                    default_if_empty(&entry.origin, "manual"),
                    ts
                ])?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn update_glossary(&self, entry: &GlossaryEntry) -> Result<()> {
        if entry.source.trim().is_empty() || entry.target.trim().is_empty() {
            anyhow::bail!("术语的原文和译文都不能为空");
        }
        self.conn.execute(
            "UPDATE glossary SET source = ?1, target = ?2, category = ?3, note = ?4,\n\
             approved = ?5, updated_at = ?6 WHERE id = ?7",
            params![
                entry.source.trim(),
                entry.target.trim(),
                default_if_empty(&entry.category, "通用"),
                entry.note.trim(),
                entry.approved as i64,
                now(),
                entry.id
            ],
        )?;
        Ok(())
    }

    pub fn delete_glossary(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM glossary WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn glossary_stats(&self) -> Result<GlossaryStats> {
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM glossary", [], |r| r.get(0))?;
        let approved: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM glossary WHERE approved = 1",
            [],
            |r| r.get(0),
        )?;
        let mut stmt = self.conn.prepare(
            "SELECT category, COUNT(*) FROM glossary GROUP BY category ORDER BY COUNT(*) DESC, category ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize))
        })?;
        let mut categories = Vec::new();
        for row in rows {
            categories.push(row?);
        }
        Ok(GlossaryStats {
            total: total as usize,
            approved: approved as usize,
            categories,
        })
    }

    /// 用新的导入结果替换同一来源资源包，并写入语言条目索引。
    pub fn replace_external_pack(
        &mut self,
        source: &ExternalPackSource,
        entries: &[ExternalEntry],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM external_entries WHERE pack_id = ?1",
            params![&source.id],
        )?;
        tx.execute(
            "INSERT INTO external_packs(id, name, path, kind, license, attribution, release_tag, imported_at, entries, namespaces)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                path = excluded.path,
                kind = excluded.kind,
                license = excluded.license,
                attribution = excluded.attribution,
                release_tag = excluded.release_tag,
                imported_at = excluded.imported_at,
                entries = excluded.entries,
                namespaces = excluded.namespaces",
            params![
                &source.id,
                &source.name,
                &source.path,
                &source.kind,
                &source.license,
                &source.attribution,
                &source.release_tag,
                &source.imported_at,
                source.entries as i64,
                source.namespaces as i64
            ],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO external_entries(namespace, key, source_lang, target, source_text, pack_id, pack_name)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(namespace, key, source_lang) DO UPDATE SET
                    target = excluded.target,
                    source_text = excluded.source_text,
                    pack_id = excluded.pack_id,
                    pack_name = excluded.pack_name",
            )?;
            for entry in entries {
                if entry.namespace.trim().is_empty()
                    || entry.key.trim().is_empty()
                    || entry.target.trim().is_empty()
                {
                    continue;
                }
                stmt.execute(params![
                    entry.namespace.trim(),
                    entry.key.trim(),
                    entry.source_lang.trim().to_ascii_lowercase(),
                    entry.target.trim(),
                    entry.source_text.trim(),
                    &entry.pack_id,
                    &entry.pack_name
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_external_packs(&self) -> Result<Vec<ExternalPackSource>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, path, kind, license, attribution, release_tag, imported_at, entries, namespaces
             FROM external_packs ORDER BY imported_at DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ExternalPackSource {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                kind: row.get(3)?,
                license: row.get(4)?,
                attribution: row.get(5)?,
                release_tag: row.get(6)?,
                imported_at: row.get(7)?,
                entries: row.get::<_, i64>(8)? as usize,
                namespaces: row.get::<_, i64>(9)? as usize,
            })
        })?;
        let mut packs = Vec::new();
        for row in rows {
            packs.push(row?);
        }
        Ok(packs)
    }

    pub fn external_pack_summary(&self) -> Result<ExternalPackSummary> {
        let entry_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM external_entries", [], |r| r.get(0))?;
        let namespace_count: i64 = self.conn.query_row(
            "SELECT COUNT(DISTINCT namespace) FROM external_entries",
            [],
            |r| r.get(0),
        )?;
        Ok(ExternalPackSummary {
            entry_count: entry_count as usize,
            namespace_count: namespace_count as usize,
            packs: self.list_external_packs()?,
        })
    }

    pub fn external_entries_for_reuse(&self, source_lang: &str) -> Result<Vec<ExternalEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.namespace, e.key, e.source_lang, e.target, e.source_text, e.pack_id, e.pack_name,
                    COALESCE(p.kind, '')
             FROM external_entries e
             LEFT JOIN external_packs p ON p.id = e.pack_id
             WHERE lower(e.source_lang) = lower(?1)",
        )?;
        let rows = stmt.query_map(params![source_lang], |row| {
            let kind: String = row.get(7)?;
            Ok(ExternalEntry {
                namespace: row.get(0)?,
                key: row.get(1)?,
                source_lang: row.get(2)?,
                target: row.get(3)?,
                source_text: row.get(4)?,
                pack_id: row.get(5)?,
                pack_name: row.get(6)?,
                is_cfpa: kind.to_ascii_lowercase().contains("cfpa"),
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn clear_external_packs(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM external_entries", [])?;
        tx.execute("DELETE FROM external_packs", [])?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_review(
        &self,
        unit_id: &str,
        source: &str,
        old_target: &str,
        new_target: &str,
        action: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO review_history(unit_id, source, old_target, new_target, action, created_at)\n\
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![unit_id, source, old_target, new_target, action, now()],
        )?;
        Ok(())
    }

    pub fn history_count(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM review_history", [], |r| r.get(0))?;
        Ok(count as usize)
    }
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("CAIMENG_DATA_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("caimeng_data")
}

fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn default_if_empty(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.to_string()
    } else {
        value.trim().to_string()
    }
}

fn escape_like(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<GlossaryEntry> {
    Ok(GlossaryEntry {
        id: row.get(0)?,
        source: row.get(1)?,
        target: row.get(2)?,
        category: row.get(3)?,
        note: row.get(4)?,
        approved: row.get::<_, i64>(5)? != 0,
        origin: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> Database {
        let dir = std::env::temp_dir().join(format!(
            "caimeng-db-test-{}-{}-{}",
            name,
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        Database::open_in(&dir).expect("open db")
    }

    #[test]
    fn glossary_roundtrip_and_search() {
        let db = temp_db("glossary");
        let mut entry = NewGlossaryEntry::new("Diamond Pickaxe", "钻石镐");
        entry.category = "物品".to_string();
        entry.note = "工具".to_string();
        let id = db.upsert_glossary(&entry).unwrap();
        assert!(id > 0);
        assert_eq!(db.list_glossary("diamond", false).unwrap().len(), 1);
        assert_eq!(db.list_glossary("钻石镐", false).unwrap().len(), 1);
        assert_eq!(db.list_glossary("不存在", false).unwrap().len(), 0);

        let updated = GlossaryEntry {
            id,
            source: "Diamond Pickaxe".into(),
            target: "钻石镐".into(),
            category: "工具".into(),
            note: "已审校".into(),
            approved: false,
            origin: "manual".into(),
            created_at: String::new(),
            updated_at: String::new(),
        };
        db.update_glossary(&updated).unwrap();
        assert_eq!(db.list_glossary("", true).unwrap().len(), 0);
        assert_eq!(db.list_glossary("", false).unwrap()[0].category, "工具");
        db.delete_glossary(id).unwrap();
        assert_eq!(db.glossary_stats().unwrap().total, 0);
        let _ = fs::remove_dir_all(db.data_dir());
    }

    #[test]
    fn upsert_updates_existing_pair() {
        let db = temp_db("upsert");
        let mut first = NewGlossaryEntry::new("Redstone", "红石");
        first.note = "first".into();
        let id1 = db.upsert_glossary(&first).unwrap();
        let mut second = NewGlossaryEntry::new("Redstone", "红石");
        second.note = "second".into();
        let id2 = db.upsert_glossary(&second).unwrap();
        assert_eq!(id1, id2);
        assert_eq!(db.list_glossary("", false).unwrap().len(), 1);
        assert_eq!(db.list_glossary("", false).unwrap()[0].note, "second");
        let _ = fs::remove_dir_all(db.data_dir());
    }

    #[test]
    fn settings_and_history() {
        let db = temp_db("settings");
        let settings = crate::model::AppSettings::default();
        db.save_setting("app", &settings).unwrap();
        let loaded: Option<crate::model::AppSettings> = db.load_setting("app").unwrap();
        assert_eq!(loaded.unwrap().target_lang, "zh_cn");
        db.record_review("u1", "Stone", "", "石头", "approve")
            .unwrap();
        assert_eq!(db.history_count().unwrap(), 1);
        let _ = fs::remove_dir_all(db.data_dir());
    }
}
