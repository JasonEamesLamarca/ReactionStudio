//! Loading, saving and validating project directories; the SQLite project index.
use crate::atomic::atomic_write;
use crate::format::{Project, VERSION, is_contained};
use rs_core::{Error, Result};
use rs_session::record::{SessionDir, sha256_file};
use serde_json::Value;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const FILE: &str = "project.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    Unparseable,
    UnsupportedVersion,
    PathEscapes,
    SourceMissing,
    SourceChanged,
    SessionUnreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub kind: IssueKind,
    pub detail: String,
}

fn issue(kind: IssueKind, detail: String) -> Issue {
    Issue { kind, detail }
}

fn read_value(dir: &Path) -> Result<Value> {
    let bytes = std::fs::read(dir.join(FILE))?;
    serde_json::from_slice(&bytes).map_err(|e| Error::InvalidInput(format!("{FILE}: {e}")))
}

fn version_issue(v: &Value) -> Option<Issue> {
    match v.get("version").and_then(Value::as_u64) {
        Some(n) if n == VERSION as u64 => None,
        Some(n) if n > VERSION as u64 => Some(issue(
            IssueKind::UnsupportedVersion,
            format!("project version {n} is newer than this ReactionStudio supports (version {VERSION})"),
        )),
        Some(n) => Some(issue(
            IssueKind::UnsupportedVersion,
            format!("project version {n} is not supported"),
        )),
        None => Some(issue(IssueKind::Unparseable, format!("{FILE} has no version"))),
    }
}

/// Path checks on the raw JSON, before typed parsing: session ids must be plain UUIDs and a
/// relative source location must stay inside the project directory.
fn path_issues(v: &Value) -> Vec<Issue> {
    let mut out = Vec::new();
    if let Some(list) = v.get("sessions").and_then(Value::as_array) {
        for s in list {
            let text = s.as_str().unwrap_or_default();
            if Uuid::parse_str(text).is_err() {
                out.push(issue(
                    IssueKind::PathEscapes,
                    format!("session entry {s} is not a session id"),
                ));
            }
        }
    }
    if let Some(loc) = v.pointer("/source/location").and_then(Value::as_str) {
        let p = Path::new(loc);
        if !p.is_absolute() && !is_contained(p) {
            out.push(issue(
                IssueKind::PathEscapes,
                format!("source location '{loc}' escapes the project directory"),
            ));
        }
    }
    out
}

/// Load `dir/project.json`. Newer versions, unsafe paths and malformed files are errors.
pub fn load(dir: &Path) -> Result<Project> {
    rs_core::paths::check_local(dir)?;
    let v = read_value(dir)?;
    if let Some(i) = version_issue(&v) {
        return Err(Error::InvalidInput(i.detail));
    }
    if let Some(i) = path_issues(&v).into_iter().next() {
        return Err(Error::InvalidInput(i.detail));
    }
    serde_json::from_value(v).map_err(|e| Error::InvalidInput(format!("{FILE}: {e}")))
}

/// Write `dir/project.json` atomically (pretty JSON, trailing newline); creates the directory layout.
pub fn save(dir: &Path, p: &Project) -> Result<()> {
    rs_core::paths::check_local(dir)?;
    for sub in ["sessions", "transcripts", "subtitles", "exports"] {
        std::fs::create_dir_all(dir.join(sub))?;
    }
    let mut bytes = serde_json::to_vec_pretty(p).map_err(|e| Error::InvalidInput(format!("{FILE}: {e}")))?;
    bytes.push(b'\n');
    atomic_write(&dir.join(FILE), &bytes)
}

/// Every problem found in the project directory (empty = valid). Hashes the source file.
pub fn validate(dir: &Path) -> Result<Vec<Issue>> {
    let v = match read_value(dir) {
        Ok(v) => v,
        Err(Error::InvalidInput(m)) => return Ok(vec![issue(IssueKind::Unparseable, m)]),
        Err(e) => return Err(e),
    };
    let mut out: Vec<Issue> = version_issue(&v).into_iter().collect();
    out.extend(path_issues(&v));
    if !out.is_empty() {
        return Ok(out);
    }
    let p: Project = match serde_json::from_value(v) {
        Ok(p) => p,
        Err(e) => return Ok(vec![issue(IssueKind::Unparseable, format!("{FILE}: {e}"))]),
    };
    match p.source_path(dir) {
        Err(e) => out.push(issue(IssueKind::PathEscapes, e.to_string())),
        Ok(src) if !src.is_file() => out.push(issue(
            IssueKind::SourceMissing,
            format!("source {} not found", src.display()),
        )),
        Ok(src) => {
            let size = std::fs::metadata(&src)?.len();
            if size != p.source.size || sha256_file(&src)? != p.source.sha256 {
                out.push(issue(
                    IssueKind::SourceChanged,
                    format!("source {} differs from the recorded one", src.display()),
                ));
            }
        }
    }
    for id in &p.sessions {
        let sd = SessionDir {
            root: p.session_path(dir, *id),
        };
        if let Err(e) = sd
            .meta()
            .and_then(|_| std::fs::metadata(sd.journal()).map_err(Error::from))
        {
            out.push(issue(IssueKind::SessionUnreadable, format!("session {id}: {e}")));
        }
    }
    Ok(out)
}

/// One row of the project index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub id: Uuid,
    pub name: String,
    pub path: PathBuf,
    pub updated_utc: i64,
}

/// Recently used projects (SQLite). Holds no project data, only where projects are.
pub struct Index {
    conn: rusqlite::Connection,
}

fn dberr(e: rusqlite::Error) -> Error {
    Error::Io(std::io::Error::other(format!("project index: {e}")))
}

impl Index {
    /// `$XDG_DATA_HOME/reactionstudio/index.sqlite` (LOCALAPPDATA on Windows, ~/.local/share otherwise).
    pub fn default_path() -> Result<PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
            .ok_or_else(|| Error::InvalidInput("no data directory (HOME not set)".into()))?;
        Ok(base.join("reactionstudio").join("index.sqlite"))
    }

    pub fn open(path: &Path) -> Result<Index> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = rusqlite::Connection::open(path).map_err(dberr)?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, name TEXT NOT NULL, path TEXT NOT NULL, updated_utc INTEGER NOT NULL)",
            [],
        )
        .map_err(dberr)?;
        Ok(Index { conn })
    }

    pub fn upsert(&self, p: &Project, dir: &Path) -> Result<()> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let abs = std::path::absolute(dir)?;
        self.conn
            .execute(
                "INSERT INTO projects (id, name, path, updated_utc) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name, path = excluded.path, updated_utc = excluded.updated_utc",
                rusqlite::params![p.id.to_string(), p.name, abs.to_string_lossy(), now],
            )
            .map_err(dberr)?;
        Ok(())
    }

    /// Most recently updated first.
    pub fn list(&self) -> Result<Vec<IndexEntry>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, path, updated_utc FROM projects ORDER BY updated_utc DESC, name")
            .map_err(dberr)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(dberr)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, path, updated_utc) = row.map_err(dberr)?;
            let id = Uuid::parse_str(&id).map_err(|e| Error::InvalidInput(format!("project index: {e}")))?;
            out.push(IndexEntry {
                id,
                name,
                path: PathBuf::from(path),
                updated_utc,
            });
        }
        Ok(out)
    }

    pub fn remove(&self, id: Uuid) -> Result<()> {
        self.conn
            .execute("DELETE FROM projects WHERE id = ?1", [id.to_string()])
            .map_err(dberr)?;
        Ok(())
    }
}
