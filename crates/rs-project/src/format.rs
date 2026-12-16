//! `project.json`, version 1 (see docs/project-format.md).
use rs_core::{Error, Result};
use rs_export::ExportSettings;
use rs_media::MediaSource;
use rs_session::record::{SessionDir, sha256_file};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

pub const VERSION: u32 = 1;

/// The original media. `location` is an absolute path, or a path relative to the project
/// directory that stays inside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    pub location: String,
    pub sha256: String,
    pub size: u64,
}

impl SourceRef {
    /// Reference an existing local file by its absolute path, hash and size.
    pub fn from_file(path: &Path) -> Result<SourceRef> {
        let abs = std::path::absolute(path)?;
        Ok(SourceRef {
            location: abs.to_string_lossy().into_owned(),
            sha256: sha256_file(&abs)?,
            size: std::fs::metadata(&abs)?.len(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub id: Uuid,
    pub name: String,
    pub source: SourceRef,
    /// Session ids; each lives in `sessions/<id>/`.
    pub sessions: Vec<Uuid>,
    /// Layout, mix and encoding settings (single source of truth).
    pub export: ExportSettings,
}

/// A relative path made only of normal components (no `..`, root or prefix).
pub(crate) fn is_contained(rel: &Path) -> bool {
    rel.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

impl Project {
    pub fn new(name: &str, source: SourceRef) -> Project {
        Project {
            version: VERSION,
            id: Uuid::new_v4(),
            name: name.to_string(),
            source,
            sessions: Vec::new(),
            export: ExportSettings::default(),
        }
    }

    pub fn session_path(&self, dir: &Path, id: Uuid) -> PathBuf {
        dir.join("sessions").join(id.to_string())
    }

    /// An existing session of this project.
    pub fn session(&self, dir: &Path, id: Uuid) -> Result<SessionDir> {
        if !self.sessions.contains(&id) {
            return Err(Error::InvalidInput(format!(
                "session {id} is not part of this project"
            )));
        }
        let root = self.session_path(dir, id);
        if !root.is_dir() {
            return Err(Error::InvalidInput(format!(
                "session directory {} is missing",
                root.display()
            )));
        }
        Ok(SessionDir { root })
    }

    pub fn exports_dir(&self, dir: &Path) -> PathBuf {
        dir.join("exports")
    }

    pub fn transcripts_dir(&self, dir: &Path) -> PathBuf {
        dir.join("transcripts")
    }

    pub fn subtitles_dir(&self, dir: &Path) -> PathBuf {
        dir.join("subtitles")
    }

    /// The edited subtitles of session `id` (`subtitles/<id>.cues.json`).
    pub fn cues_path(&self, dir: &Path, id: Uuid) -> PathBuf {
        self.subtitles_dir(dir).join(format!("{id}.cues.json"))
    }

    /// Resolved source path; relative locations must stay inside the project directory.
    pub fn source_path(&self, dir: &Path) -> Result<PathBuf> {
        let loc = Path::new(&self.source.location);
        if loc.is_absolute() {
            Ok(loc.to_path_buf())
        } else if is_contained(loc) {
            Ok(dir.join(loc))
        } else {
            Err(Error::InvalidInput(format!(
                "source location '{}' escapes the project directory",
                self.source.location
            )))
        }
    }

    pub fn source_media(&self, dir: &Path) -> Result<MediaSource> {
        Ok(MediaSource::File(self.source_path(dir)?))
    }
}
