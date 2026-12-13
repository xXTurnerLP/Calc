//! Permanent step history in SQLite. Every committed step is written immediately (WAL), so a
//! crash loses nothing. History is a tree: `parent` is the step whose result this one started
//! from, and forking just means committing with an older parent.

use crate::engine::AngleUnit;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub type Result<T> = rusqlite::Result<T>;

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: i64,
    pub parent: Option<i64>,
    /// As typed, e.g. `* 2`.
    pub expr: String,
    /// With the previous result written out, e.g. `(5 + 3) * 2` (R-43).
    pub full_expr: String,
    /// Display text of the result.
    pub result: String,
    /// Lossless `Value::to_storage` form, used to continue from this step.
    pub value: String,
    /// The settings this step was evaluated with, so a replay gives the same result (R-40).
    pub angle: AngleUnit,
    pub word_bits: u32,
    pub signed: bool,
    pub wrap: bool,
    pub created_ms: i64,
    pub pinned: bool,
    /// Free text the user attached (R-47); empty means none.
    pub note: String,
}

pub struct NewStep<'a> {
    pub parent: Option<i64>,
    pub expr: &'a str,
    pub full_expr: &'a str,
    pub result: &'a str,
    pub value: &'a str,
    pub angle: AngleUnit,
    pub word_bits: u32,
    pub signed: bool,
    pub wrap: bool,
}

pub struct History {
    conn: Connection,
}

const COLUMNS: &str = "id, parent_id, expr, full_expr, result, value, angle, created_ms, pinned, \
                       word_bits, signed, wrap, note";

const MATCHES: &str = "expr LIKE ?1 ESCAPE '\\' OR full_expr LIKE ?1 ESCAPE '\\' \
                       OR result LIKE ?1 ESCAPE '\\' OR note LIKE ?1 ESCAPE '\\'";

/// A LIKE pattern matching `text` anywhere, with `%` and `_` in it taken literally.
fn like_pattern(text: &str) -> String {
    let mut p = String::with_capacity(text.len() + 2);
    p.push('%');
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            p.push('\\');
        }
        p.push(c);
    }
    p.push('%');
    p
}

impl History {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(
                "CREATE TABLE steps (
                    id          INTEGER PRIMARY KEY,
                    parent_id   INTEGER REFERENCES steps(id) ON DELETE SET NULL,
                    expr        TEXT NOT NULL,
                    full_expr   TEXT NOT NULL,
                    result      TEXT NOT NULL,
                    value       TEXT NOT NULL,
                    angle       TEXT NOT NULL,
                    created_ms  INTEGER NOT NULL,
                    pinned      INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE INDEX steps_created ON steps(created_ms);
                 CREATE TABLE state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 PRAGMA user_version = 1;",
            )?;
        }
        if version < 2 {
            // Older steps were evaluated before these settings existed: the defaults they had.
            conn.execute_batch(
                "BEGIN;
                 ALTER TABLE steps ADD COLUMN word_bits INTEGER NOT NULL DEFAULT 64;
                 ALTER TABLE steps ADD COLUMN signed    INTEGER NOT NULL DEFAULT 1;
                 ALTER TABLE steps ADD COLUMN wrap      INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE steps ADD COLUMN note      TEXT    NOT NULL DEFAULT '';
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        Ok(Self { conn })
    }

    pub fn append(&self, s: &NewStep) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO steps (parent_id, expr, full_expr, result, value, angle, created_ms,
                                word_bits, signed, wrap)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                s.parent,
                s.expr,
                s.full_expr,
                s.result,
                s.value,
                angle_str(s.angle),
                now_ms(),
                s.word_bits,
                s.signed,
                s.wrap,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn count(&self) -> Result<usize> {
        self.conn
            .query_row("SELECT COUNT(*) FROM steps", [], |r| r.get::<_, i64>(0))
            .map(|n| n as usize)
    }

    /// Steps in commit order (oldest first), starting at row `offset`.
    pub fn page(&self, offset: usize, limit: usize) -> Result<Vec<Step>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM steps ORDER BY id LIMIT ?1 OFFSET ?2"
        ))?;
        stmt.query_map(params![limit as i64, offset as i64], step_from_row)?
            .collect()
    }

    /// Ids of the steps whose expression, full expression, result or note contains `text`,
    /// ignoring ASCII case (R-46). Oldest first. This scans every step (about 250 ms per
    /// million on a slow machine), so the app runs it off the UI thread.
    pub fn search(&self, text: &str) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("SELECT id FROM steps WHERE {MATCHES} ORDER BY id"))?;
        stmt.query_map([like_pattern(text)], |r| r.get(0))?
            .collect()
    }

    /// These steps, oldest first. Missing ids are skipped.
    pub fn steps(&self, ids: &[i64]) -> Result<Vec<Step>> {
        // Integers only, so writing them into the SQL is safe.
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM steps WHERE id IN ({}) ORDER BY id",
            list.join(",")
        ))?;
        stmt.query_map([], step_from_row)?.collect()
    }

    /// The database file, so another thread can open its own connection. None in memory.
    pub fn path(&self) -> Option<std::path::PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from)
    }

    /// The step just before (`older`) or after step `id`; with no `id`, the newest step.
    pub fn adjacent(&self, id: Option<i64>, older: bool) -> Result<Option<Step>> {
        let sql = if older {
            format!("SELECT {COLUMNS} FROM steps WHERE id < ?1 ORDER BY id DESC LIMIT 1")
        } else {
            format!("SELECT {COLUMNS} FROM steps WHERE id > ?1 ORDER BY id LIMIT 1")
        };
        self.conn
            .query_row(&sql, [id.unwrap_or(i64::MAX)], step_from_row)
            .optional()
    }

    pub fn get(&self, id: i64) -> Result<Option<Step>> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM steps WHERE id = ?1"),
                [id],
                step_from_row,
            )
            .optional()
    }

    pub fn last(&self) -> Result<Option<Step>> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM steps ORDER BY id DESC LIMIT 1"),
                [],
                step_from_row,
            )
            .optional()
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE steps SET pinned = ?1 WHERE id = ?2",
            params![pinned, id],
        )?;
        Ok(())
    }

    /// Attach a note to a step (R-47). Blank text removes it.
    pub fn set_note(&self, id: i64, note: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE steps SET note = ?1 WHERE id = ?2",
            params![note.trim(), id],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM steps WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Delete unpinned steps older than `days`. Returns how many were deleted.
    pub fn delete_older_than_days(&self, days: u32) -> Result<usize> {
        let cutoff = now_ms() - i64::from(days) * 86_400_000;
        self.conn.execute(
            "DELETE FROM steps WHERE pinned = 0 AND created_ms < ?1",
            [cutoff],
        )
    }

    /// Keep only the newest `n` unpinned steps. Returns how many were deleted.
    pub fn keep_last(&self, n: usize) -> Result<usize> {
        self.conn.execute(
            "DELETE FROM steps WHERE pinned = 0 AND id NOT IN
               (SELECT id FROM steps WHERE pinned = 0 ORDER BY id DESC LIMIT ?1)",
            [n as i64],
        )
    }

    /// Reclaim disk space after a prune.
    pub fn vacuum(&self) -> Result<()> {
        self.conn.execute_batch("VACUUM")
    }

    pub fn size_bytes(&self) -> Result<u64> {
        self.conn.query_row(
            "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
            [],
            |r| r.get::<_, i64>(0).map(|n| n as u64),
        )
    }

    pub fn state(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM state WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
    }

    pub fn set_state(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO state (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }
}

fn step_from_row(r: &Row) -> Result<Step> {
    Ok(Step {
        id: r.get(0)?,
        parent: r.get(1)?,
        expr: r.get(2)?,
        full_expr: r.get(3)?,
        result: r.get(4)?,
        value: r.get(5)?,
        angle: angle_from_str(&r.get::<_, String>(6)?),
        created_ms: r.get(7)?,
        pinned: r.get(8)?,
        word_bits: r.get(9)?,
        signed: r.get(10)?,
        wrap: r.get(11)?,
        note: r.get(12)?,
    })
}

pub fn angle_str(a: AngleUnit) -> &'static str {
    match a {
        AngleUnit::Deg => "deg",
        AngleUnit::Rad => "rad",
        AngleUnit::Grad => "grad",
    }
}

pub fn angle_from_str(s: &str) -> AngleUnit {
    match s {
        "rad" => AngleUnit::Rad,
        "grad" => AngleUnit::Grad,
        _ => AngleUnit::Deg,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Where the database lives: `$CALC_DATA_DIR` if set (portable installs, testing), else
/// `%APPDATA%\Calc` on Windows and `$XDG_DATA_HOME/calc` (or `~/.local/share/calc`) elsewhere.
pub fn data_dir() -> Option<std::path::PathBuf> {
    use std::env::var_os;
    use std::path::PathBuf;
    if let Some(dir) = var_os("CALC_DATA_DIR") {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        var_os("APPDATA").map(|d| PathBuf::from(d).join("Calc"))
    } else {
        var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|d| d.join("calc"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(h: &History, parent: Option<i64>, expr: &str) -> i64 {
        h.append(&NewStep {
            parent,
            expr,
            full_expr: expr,
            result: "1",
            value: "1/1",
            angle: AngleUnit::Rad,
            word_bits: 16,
            signed: false,
            wrap: true,
        })
        .unwrap()
    }

    #[test]
    fn append_and_read_back() {
        let h = History::open_in_memory().unwrap();
        assert_eq!(h.last().unwrap(), None);
        let a = add(&h, None, "1 + 1");
        let b = add(&h, Some(a), "* 2");
        assert_eq!(h.count().unwrap(), 2);
        let step = h.get(b).unwrap().unwrap();
        assert_eq!(step.parent, Some(a));
        assert_eq!(step.expr, "* 2");
        assert_eq!(step.angle, AngleUnit::Rad);
        assert_eq!((step.word_bits, step.signed, step.wrap), (16, false, true));
        assert_eq!(h.last().unwrap().unwrap().id, b);
        let page = h.page(1, 10).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, b);
    }

    #[test]
    fn pruning_keeps_pinned_and_unlinks_parents() {
        let h = History::open_in_memory().unwrap();
        let ids: Vec<i64> = (0..10).map(|i| add(&h, None, &i.to_string())).collect();
        let child = add(&h, Some(ids[1]), "child");
        h.set_pinned(ids[0], true).unwrap();
        // 10 unpinned (ids[1..10] + child); keeping 3 deletes ids[1..8]. Pinned ids[0] stays.
        assert_eq!(h.keep_last(3).unwrap(), 7);
        assert!(h.get(ids[0]).unwrap().unwrap().pinned);
        assert_eq!(h.get(child).unwrap().unwrap().parent, None);
        assert_eq!(h.count().unwrap(), 4);
        assert_eq!(
            h.delete_older_than_days(1).unwrap(),
            0,
            "nothing is a day old"
        );
        h.conn
            .execute(
                "UPDATE steps SET created_ms = created_ms - 2 * 86400000",
                [],
            )
            .unwrap();
        assert_eq!(
            h.delete_older_than_days(1).unwrap(),
            3,
            "now two days old; pinned stays"
        );
        assert_eq!(h.count().unwrap(), 1);
        h.delete(ids[0]).unwrap();
        assert_eq!(
            h.count().unwrap(),
            0,
            "explicit delete removes pinned steps too"
        );
    }

    #[test]
    fn notes_are_trimmed_and_blank_removes() {
        let h = History::open_in_memory().unwrap();
        let a = add(&h, None, "1");
        assert_eq!(h.get(a).unwrap().unwrap().note, "");
        h.set_note(a, "  page size \"quoted\"  ").unwrap();
        assert_eq!(h.get(a).unwrap().unwrap().note, "page size \"quoted\"");
        h.set_note(a, "   ").unwrap();
        assert_eq!(h.get(a).unwrap().unwrap().note, "");
    }

    #[test]
    fn search_matches_any_column_literally() {
        let h = History::open_in_memory().unwrap();
        let a = add(&h, None, "0xFF & mask");
        let b = add(&h, None, "50% of 8");
        let c = add(&h, None, "a_b");
        let d = add(&h, None, "a\\b");
        h.set_note(d, "Page Size").unwrap();
        let ids = |f: &str| h.search(f).unwrap();
        assert_eq!(ids("MASK"), [a], "case-insensitive");
        assert_eq!(ids("%"), [b], "% is literal");
        assert_eq!(ids("_"), [c], "_ is literal");
        assert_eq!(ids("\\"), [d], "backslash is literal");
        assert_eq!(ids("page s"), [d], "notes are searched");
        assert_eq!(ids("1"), [a, b, c, d], "results are searched");
        assert_eq!(ids("nothing"), []);
        let steps = h.steps(&[d, 999, b]).unwrap();
        let found: Vec<i64> = steps.iter().map(|s| s.id).collect();
        assert_eq!(found, [b, d], "in id order, missing skipped");
        assert!(h.steps(&[]).unwrap().is_empty());
        assert_eq!(h.path(), None);
    }

    #[test]
    fn adjacent_walks_by_id() {
        let h = History::open_in_memory().unwrap();
        assert_eq!(h.adjacent(None, true).unwrap(), None);
        let a = add(&h, None, "1");
        let b = add(&h, None, "2");
        let newest = h.adjacent(None, true).unwrap().unwrap();
        assert_eq!(newest.id, b);
        assert_eq!(h.adjacent(Some(b), true).unwrap().unwrap().id, a);
        assert_eq!(h.adjacent(Some(a), true).unwrap(), None);
        assert_eq!(h.adjacent(Some(a), false).unwrap().unwrap().id, b);
        assert_eq!(h.adjacent(Some(b), false).unwrap(), None);
    }

    #[test]
    fn state_round_trip() {
        let h = History::open_in_memory().unwrap();
        assert_eq!(h.state("input").unwrap(), None);
        h.set_state("input", "1 +").unwrap();
        h.set_state("input", "2 +").unwrap();
        assert_eq!(h.state("input").unwrap().as_deref(), Some("2 +"));
    }

    fn temp_db(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("calc-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("history.db")
    }

    #[test]
    fn version_1_database_upgrades() {
        let path = temp_db("v1");
        {
            // The schema exactly as version 1 created it.
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE steps (
                    id          INTEGER PRIMARY KEY,
                    parent_id   INTEGER REFERENCES steps(id) ON DELETE SET NULL,
                    expr        TEXT NOT NULL,
                    full_expr   TEXT NOT NULL,
                    result      TEXT NOT NULL,
                    value       TEXT NOT NULL,
                    angle       TEXT NOT NULL,
                    created_ms  INTEGER NOT NULL,
                    pinned      INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE INDEX steps_created ON steps(created_ms);
                 CREATE TABLE state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 PRAGMA user_version = 1;
                 INSERT INTO steps (expr, full_expr, result, value, angle, created_ms)
                 VALUES ('1+1', '1+1', '2', '2', 'grad', 5);",
            )
            .unwrap();
        }
        let h = History::open(&path).unwrap();
        let old = h.last().unwrap().unwrap();
        assert_eq!(old.angle, AngleUnit::Grad);
        assert_eq!((old.word_bits, old.signed, old.wrap), (64, true, false));
        assert_eq!(old.note, "");
        let new = add(&h, Some(old.id), "* 2");
        assert_eq!(h.get(new).unwrap().unwrap().word_bits, 16);
        let version: i64 = h
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 2);
        drop(h);
        // Opening again doesn't re-run the migration.
        assert_eq!(History::open(&path).unwrap().count().unwrap(), 2);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn reopening_a_file_keeps_everything() {
        let path = temp_db("reopen");
        {
            let h = History::open(&path).unwrap();
            add(&h, None, "42");
        }
        let h = History::open(&path).unwrap();
        assert_eq!(h.last().unwrap().unwrap().expr, "42");
        drop(h);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
