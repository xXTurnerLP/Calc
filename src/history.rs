//! Permanent step history in SQLite. Every committed step is written immediately (WAL), so a
//! crash loses nothing. History is a tree: `parent` is the step whose result this one started
//! from, and forking just means committing with an older parent.

use crate::engine::AngleUnit;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Result<T> = rusqlite::Result<T>;

#[derive(Debug, Clone, PartialEq, Default)]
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

/// Ids per statement when working on a selection, to keep each SQL text small.
const ID_CHUNK: usize = 500;

/// `1,2,3` for `id IN (…)`. Integers only, so writing them into the SQL is safe.
fn id_list(ids: &[i64]) -> String {
    let list: Vec<String> = ids.iter().map(i64::to_string).collect();
    list.join(",")
}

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
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM steps WHERE id IN ({}) ORDER BY id",
            id_list(ids)
        ))?;
        stmt.query_map([], step_from_row)?.collect()
    }

    /// The database file, so another thread can open its own connection. None in memory.
    pub fn path(&self) -> Option<PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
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

    /// Delete the unpinned steps among `ids` in one transaction (R-45). Pinned and missing
    /// ids are skipped. Returns how many were deleted.
    pub fn delete_unpinned(&self, ids: &[i64]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut n = 0;
        for chunk in ids.chunks(ID_CHUNK) {
            n += tx.execute(
                &format!(
                    "DELETE FROM steps WHERE pinned = 0 AND id IN ({})",
                    id_list(chunk)
                ),
                [],
            )?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// How many of `ids` are pinned steps.
    pub fn count_pinned(&self, ids: &[i64]) -> Result<usize> {
        let mut n = 0;
        for chunk in ids.chunks(ID_CHUNK) {
            n += self.conn.query_row(
                &format!(
                    "SELECT COUNT(*) FROM steps WHERE pinned = 1 AND id IN ({})",
                    id_list(chunk)
                ),
                [],
                |r| r.get::<_, i64>(0),
            )? as usize;
        }
        Ok(n)
    }

    /// Ids of the steps at rows `offset..offset + limit` in commit order, like [`Self::page`].
    pub fn page_ids(&self, offset: usize, limit: usize) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id FROM steps ORDER BY id LIMIT ?1 OFFSET ?2")?;
        stmt.query_map(params![limit as i64, offset as i64], |r| r.get(0))?
            .collect()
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

#[derive(Clone, Copy)]
pub enum Export {
    Csv,
    Json,
}

impl History {
    /// Write every step to a new timestamped file in `dir` (R-49). Returns the path and how
    /// many steps were written.
    pub fn export(&self, dir: &Path, format: Export) -> std::io::Result<(PathBuf, usize)> {
        use std::io::Write;
        let ext = match format {
            Export::Csv => "csv",
            Export::Json => "json",
        };
        // `2026-12-13T14:25:01.000Z` -> `20261213-142501` (UTC).
        let stamp: String = iso8601(now_ms())[..19]
            .chars()
            .filter_map(|c| match c {
                '-' | ':' => None,
                'T' => Some('-'),
                c => Some(c),
            })
            .collect();
        let path = dir.join(format!("calc-history-{stamp}.{ext}"));
        let mut out = std::io::BufWriter::new(std::fs::File::create_new(&path)?);
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {COLUMNS} FROM steps ORDER BY id"))
            .map_err(std::io::Error::other)?;
        let rows = stmt
            .query_map([], step_from_row)
            .map_err(std::io::Error::other)?;
        let mut n = 0;
        if let Export::Csv = format {
            let names: Vec<_> = export_fields(&Step::default()).map(|f| f.0).into();
            writeln!(out, "{}", names.join(","))?;
        } else {
            write!(out, "[")?;
        }
        for step in rows {
            let fields = export_fields(&step.map_err(std::io::Error::other)?);
            let line: Vec<String> = match format {
                Export::Csv => fields.iter().map(|(_, v)| csv_field(v)).collect(),
                Export::Json => fields
                    .iter()
                    .map(|(k, v)| format!("\"{k}\":{}", v.json()))
                    .collect(),
            };
            match format {
                Export::Csv => writeln!(out, "{}", line.join(","))?,
                Export::Json => {
                    let sep = if n == 0 { "" } else { "," };
                    write!(out, "{sep}\n{{{}}}", line.join(","))?
                }
            }
            n += 1;
        }
        if let Export::Json = format {
            writeln!(out, "\n]")?;
        }
        out.flush()?;
        Ok((path, n))
    }
}

/// An exported value: JSON needs to know text from numbers, CSV doesn't.
enum Field {
    Text(String),
    Literal(String),
}

impl Field {
    fn json(&self) -> String {
        match self {
            Field::Literal(s) => s.clone(),
            Field::Text(s) => {
                let mut out = String::from('"');
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                        c => out.push(c),
                    }
                }
                out.push('"');
                out
            }
        }
    }
}

/// RFC 4180: quote a field holding a comma, quote or line break, doubling its quotes. JSON's
/// `null` is an empty CSV field.
fn csv_field(f: &Field) -> String {
    let s = match f {
        Field::Literal(s) if s == "null" => "",
        Field::Literal(s) | Field::Text(s) => s,
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn export_fields(s: &Step) -> [(&'static str, Field); 12] {
    use Field::{Literal, Text};
    [
        ("id", Literal(s.id.to_string())),
        (
            "parent",
            Literal(s.parent.map_or("null".into(), |p| p.to_string())),
        ),
        ("created", Text(iso8601(s.created_ms))),
        ("expr", Text(s.expr.clone())),
        ("full_expr", Text(s.full_expr.clone())),
        ("result", Text(s.result.clone())),
        ("note", Text(s.note.clone())),
        ("pinned", Literal(s.pinned.to_string())),
        ("angle", Text(angle_str(s.angle).into())),
        ("word_bits", Literal(s.word_bits.to_string())),
        ("signed", Literal(s.signed.to_string())),
        ("wrap", Literal(s.wrap.to_string())),
    ]
}

/// Milliseconds since the Unix epoch as `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn iso8601(ms: i64) -> String {
    let (days, ms) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let (y, m, d) = civil_from_days(days);
    let s = ms / 1000;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        s / 3600,
        s / 60 % 60,
        s % 60,
        ms % 1000
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian (year, month, day). Howard Hinnant's
/// algorithm: shift to years starting in March so the leap day is last, then split into
/// 400-year eras of 146097 days.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11], March = 0
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Where exports go: Documents if there is one, else the home folder, else the data dir.
pub fn export_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    home.map(PathBuf::from)
        .map(|h| {
            let docs = h.join("Documents");
            if docs.is_dir() { docs } else { h }
        })
        .or_else(data_dir)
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
pub fn data_dir() -> Option<PathBuf> {
    use std::env::var_os;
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
    fn deleting_a_selection_skips_pinned() {
        let h = History::open_in_memory().unwrap();
        // More than one chunk, so the transaction spans several statements.
        let ids: Vec<i64> = (0..1200).map(|i| add(&h, None, &i.to_string())).collect();
        let child = add(&h, Some(ids[5]), "child");
        h.set_pinned(ids[3], true).unwrap();
        h.set_pinned(ids[1100], true).unwrap();
        assert_eq!(h.page_ids(2, 3).unwrap(), &ids[2..5]);

        let mut selected = ids[..1150].to_vec();
        selected.push(9999);
        assert_eq!(h.count_pinned(&selected).unwrap(), 2);
        assert_eq!(h.delete_unpinned(&selected).unwrap(), 1148);
        assert!(h.get(ids[3]).unwrap().unwrap().pinned);
        assert!(h.get(ids[1100]).unwrap().is_some());
        assert_eq!(h.get(child).unwrap().unwrap().parent, None);
        assert_eq!(h.count().unwrap(), 1200 + 1 - 1148);
        assert_eq!(h.delete_unpinned(&[]).unwrap(), 0);
        assert_eq!(h.count_pinned(&[]).unwrap(), 0);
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
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(11_017), (2000, 3, 1));
        assert_eq!(civil_from_days(-719_468), (0, 3, 1));
        assert_eq!(civil_from_days(2_932_896), (9999, 12, 31));
        assert_eq!(iso8601(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso8601(1_709_164_799_999), "2024-02-28T23:59:59.999Z");
        assert_eq!(iso8601(-1), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn field_escaping() {
        use Field::{Literal, Text};
        assert_eq!(csv_field(&Text("1 + 2".into())), "1 + 2");
        assert_eq!(csv_field(&Text("max(1,2)".into())), "\"max(1,2)\"");
        assert_eq!(csv_field(&Text("say \"hi\"".into())), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field(&Text("a\nb".into())), "\"a\nb\"");
        assert_eq!(csv_field(&Literal("null".into())), "");
        assert_eq!(Literal("null".into()).json(), "null");
        assert_eq!(
            Text("a\"b\\c\nd\u{1}é".into()).json(),
            "\"a\\\"b\\\\c\\nd\\u0001é\""
        );
    }

    #[test]
    fn export_writes_csv_and_json() {
        let path = temp_db("export");
        let dir = path.parent().unwrap();
        let h = History::open_in_memory().unwrap();
        let a = add(&h, None, "max(1,2)");
        add(&h, Some(a), "* \"2\"");
        h.set_note(a, "first").unwrap();
        h.conn
            .execute("UPDATE steps SET created_ms = 0", [])
            .unwrap();

        let (csv, n) = h.export(dir, Export::Csv).unwrap();
        assert_eq!(n, 2);
        assert!(csv.to_str().unwrap().ends_with(".csv"));
        let csv = std::fs::read_to_string(csv).unwrap();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines,
            [
                "id,parent,created,expr,full_expr,result,note,pinned,angle,word_bits,signed,wrap",
                "1,,1970-01-01T00:00:00.000Z,\"max(1,2)\",\"max(1,2)\",1,first,false,rad,16,false,true",
                "2,1,1970-01-01T00:00:00.000Z,\"* \"\"2\"\"\",\"* \"\"2\"\"\",1,,false,rad,16,false,true",
            ]
        );

        let (json, _) = h.export(dir, Export::Json).unwrap();
        let json = std::fs::read_to_string(json).unwrap();
        assert!(
            json.starts_with(
                "[\n{\"id\":1,\"parent\":null,\"created\":\"1970-01-01T00:00:00.000Z\""
            )
        );
        assert!(json.contains("\n{\"id\":2,\"parent\":1,"));
        assert!(json.contains("\"expr\":\"* \\\"2\\\"\""));
        assert!(json.contains("\"pinned\":false,\"angle\":\"rad\",\"word_bits\":16"));
        assert!(json.ends_with("}\n]\n"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn state_round_trip() {
        let h = History::open_in_memory().unwrap();
        assert_eq!(h.state("input").unwrap(), None);
        h.set_state("input", "1 +").unwrap();
        h.set_state("input", "2 +").unwrap();
        assert_eq!(h.state("input").unwrap().as_deref(), Some("2 +"));
    }

    fn temp_db(name: &str) -> PathBuf {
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
