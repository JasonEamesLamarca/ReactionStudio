//! Duplicate, archive and restore whole projects.
//!
//! Every operation builds its result in a staging path beside the destination and renames it into
//! place at the end, so a failure leaves no half-written project or archive. The project being
//! copied or archived is only read (spec §14: originals are never modified).
use crate::format::{Project, is_contained};
use crate::guard::guard_output;
use crate::store::{Index, load, save};
use rs_core::{Error, Result};
use rs_session::record::sha256_file;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The directories that belong to a project (besides `project.json`), in archive order.
const DATA_DIRS: [&str; 3] = ["sessions", "transcripts", "subtitles"];
const EXPORTS: &str = "exports";
const MEDIA: &str = "media";
const PROJECT_FILE: &str = "project.json";

fn invalid(m: impl Into<String>) -> Error {
    Error::InvalidInput(m.into())
}

/// `dst` does not exist, or is an empty directory.
fn ensure_empty(dst: &Path) -> Result<()> {
    rs_core::paths::check_local(dst)?;
    match std::fs::symlink_metadata(dst) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
        Ok(m) if m.is_dir() && std::fs::read_dir(dst)?.next().is_none() => Ok(()),
        Ok(_) => Err(invalid(format!(
            "{} already exists and is not an empty folder",
            dst.display()
        ))),
    }
}

/// A fresh path beside `dst` for building it (`.<name>.rs-<what>-<uuid>`).
fn staging_beside(dst: &Path, what: &str) -> Result<PathBuf> {
    let name = dst
        .file_name()
        .ok_or_else(|| invalid(format!("{} has no file name", dst.display())))?
        .to_string_lossy()
        .into_owned();
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    Ok(parent.join(format!(".{name}.rs-{what}-{}", Uuid::new_v4().simple())))
}

/// Move the finished staging directory to `dst` (an empty `dst` directory is replaced).
fn put_in_place(staging: &Path, dst: &Path) -> Result<()> {
    if dst.is_dir() {
        std::fs::remove_dir(dst)?; // empty: checked by ensure_empty
    }
    std::fs::rename(staging, dst)?;
    Ok(())
}

/// Regular files under `root/rel` (recursively, sorted, symlinks skipped) as paths relative to
/// `root`.
fn files_under(root: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let dir = root.join(rel);
    let mut entries: Vec<_> = match std::fs::read_dir(&dir) {
        Ok(rd) => rd.collect::<std::io::Result<_>>()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let ft = e.file_type()?;
        let r = rel.join(e.file_name());
        if ft.is_dir() {
            files_under(root, &r, out)?;
        } else if ft.is_file() {
            out.push(r);
        }
    }
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path, rel: &str) -> Result<()> {
    let mut files = Vec::new();
    files_under(src, Path::new(rel), &mut files)?;
    for f in files {
        let to = dst.join(&f);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::copy(src.join(&f), &to)?;
    }
    Ok(())
}

/// Run `f` on a staging path; on error the staging path is removed.
fn staged<T>(staging: &Path, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let r = f();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(staging);
        let _ = std::fs::remove_file(staging);
    }
    r
}

/// Copy the project at `src` to the new folder `dst` under `name`: a new id; `sessions/`,
/// `transcripts/` and `subtitles/` are copied, `exports/` is not, and the original video is
/// referenced (by absolute path), never copied. The copy is registered in `index`.
pub fn duplicate(src: &Path, dst: &Path, name: &str, index: &Index) -> Result<Project> {
    let p = load(src)?;
    let name = name.trim();
    if name.is_empty() {
        return Err(invalid("project name is empty"));
    }
    ensure_empty(dst)?;
    let source = std::path::absolute(p.source_path(src)?)?;
    let staging = staging_beside(dst, "copy")?;
    let q = staged(&staging, || {
        std::fs::create_dir(&staging)?;
        for d in DATA_DIRS {
            copy_tree(src, &staging, d)?;
        }
        let mut q = p.clone();
        q.id = Uuid::new_v4();
        q.name = name.to_string();
        q.source.location = source.to_string_lossy().into_owned();
        save(&staging, &q)?;
        put_in_place(&staging, dst)?;
        Ok(q)
    })?;
    index.upsert(&q, dst)?;
    Ok(q)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArchiveOptions {
    /// Store the original video at `media/<file name>` and point the archived project at it.
    pub include_source: bool,
    /// Include `exports/`.
    pub include_exports: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveReport {
    /// Entries in the archive, `project.json` included.
    pub files: usize,
    /// Size of the archive.
    pub bytes: u64,
}

/// `rel` as a zip entry name (`/` separators). Non-UTF-8 names are refused.
fn entry_name(rel: &Path) -> Result<String> {
    let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    parts
        .map(|p| p.join("/"))
        .ok_or_else(|| invalid(format!("{} has a name that is not valid UTF-8", rel.display())))
}

/// Already-compressed media are stored; text files are deflated.
fn options_for(name: &str, size: u64) -> zip::write::SimpleFileOptions {
    let text = [".json", ".jsonl", ".srt", ".vtt", ".ass", ".txt"]
        .iter()
        .any(|e| name.to_ascii_lowercase().ends_with(e));
    let method = if text {
        zip::CompressionMethod::Deflated
    } else {
        zip::CompressionMethod::Stored
    };
    zip::write::SimpleFileOptions::default()
        .compression_method(method)
        .large_file(size >= u32::MAX as u64)
}

fn zip_err(e: zip::result::ZipError) -> Error {
    match e {
        zip::result::ZipError::Io(e) => Error::Io(e),
        e => invalid(format!("archive: {e}")),
    }
}

/// Write the project at `dir` to the zip file `out`, project files at the archive root. With
/// `include_source` the original video is stored at `media/<file name>` and the archived
/// `project.json` points there; otherwise it keeps (an absolute path to) the original. The
/// project on disk is not changed.
pub fn archive(dir: &Path, out: &Path, o: &ArchiveOptions) -> Result<ArchiveReport> {
    let p = load(dir)?;
    guard_output(&p, dir, out)?;
    let source = std::path::absolute(p.source_path(dir)?)?;
    let mut q = p.clone();
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    let mut rels = Vec::new();
    for d in DATA_DIRS {
        files_under(dir, Path::new(d), &mut rels)?;
    }
    if o.include_exports {
        files_under(dir, Path::new(EXPORTS), &mut rels)?;
    }
    let out_abs = std::path::absolute(out)?;
    for r in rels {
        let abs = dir.join(&r);
        if std::path::absolute(&abs)? == out_abs {
            continue; // never archive the archive itself
        }
        entries.push((entry_name(&r)?, abs));
    }
    if o.include_source {
        if !source.is_file() {
            return Err(invalid(format!("source {} not found", source.display())));
        }
        // restore checks the archived copy against the recorded size and sha256: refuse here,
        // while the user can still act, rather than write an archive that can never be restored
        if std::fs::metadata(&source)?.len() != q.source.size || sha256_file(&source)? != q.source.sha256 {
            return Err(invalid(format!(
                "the source {} has changed since the project was created (its sha256 no longer \
                 matches); archive without the original video, or put the original file back",
                source.display()
            )));
        }
        let fname = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| invalid(format!("{} has a name that is not valid UTF-8", source.display())))?;
        let rel = format!("{MEDIA}/{fname}");
        entries.push((rel.clone(), source.clone()));
        q.source.location = rel;
    } else {
        q.source.location = source.to_string_lossy().into_owned();
    }
    let mut pj = serde_json::to_vec_pretty(&q).map_err(|e| invalid(format!("{PROJECT_FILE}: {e}")))?;
    pj.push(b'\n');

    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = staging_beside(out, "zip")?;
    staged(&tmp, || {
        let mut z = zip::ZipWriter::new(BufWriter::new(File::create(&tmp)?));
        z.start_file(PROJECT_FILE, options_for(PROJECT_FILE, pj.len() as u64))
            .map_err(zip_err)?;
        z.write_all(&pj)?;
        for (name, path) in &entries {
            let size = std::fs::metadata(path)?.len();
            z.start_file(name.as_str(), options_for(name, size))
                .map_err(zip_err)?;
            std::io::copy(&mut BufReader::new(File::open(path)?), &mut z)?;
        }
        let w = z.finish().map_err(zip_err)?;
        let f = w.into_inner().map_err(|e| Error::Io(e.into_error()))?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, out)?;
        Ok(())
    })?;
    Ok(ArchiveReport {
        files: entries.len() + 1,
        bytes: std::fs::metadata(out)?.len(),
    })
}

/// Unpack the project archive `zip` into `dst` (absent or empty) and register it in `index`.
/// Entries that would land outside `dst`, links, corrupt or truncated archives and an included
/// source whose SHA-256 differs from the recorded one are refused, leaving nothing behind. A
/// project whose id is already in the index gets a new id.
pub fn restore(zip: &Path, dst: &Path, index: &Index) -> Result<Project> {
    ensure_empty(dst)?;
    let f = File::open(zip)?;
    let mut ar = zip::ZipArchive::new(BufReader::new(f)).map_err(|e| {
        invalid(format!(
            "{} is not a readable project archive: {e}",
            zip.display()
        ))
    })?;
    // check every name before writing anything
    let mut names = Vec::with_capacity(ar.len());
    for i in 0..ar.len() {
        let e = ar.by_index(i).map_err(zip_err)?;
        let name = e.name().map_err(zip_err)?.into_owned();
        let rel = PathBuf::from(&name);
        if e.is_symlink()
            || name.contains('\\')
            || !is_contained(&rel)
            || e.enclosed_name()
                .is_none_or(|p| p != rel.components().collect::<PathBuf>())
        {
            return Err(invalid(format!(
                "archive entry '{name}' would be written outside the project (unsafe); nothing was restored"
            )));
        }
        names.push((rel, e.is_dir()));
    }
    if !names.iter().any(|(r, d)| !d && r == Path::new(PROJECT_FILE)) {
        return Err(invalid(format!(
            "{} has no {PROJECT_FILE} at its root",
            zip.display()
        )));
    }
    let staging = staging_beside(dst, "restore")?;
    let p = staged(&staging, || {
        std::fs::create_dir(&staging)?;
        for (i, (rel, is_dir)) in names.iter().enumerate() {
            let to = staging.join(rel);
            if *is_dir {
                std::fs::create_dir_all(&to)?;
                continue;
            }
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d)?;
            }
            let mut e = ar.by_index(i).map_err(zip_err)?;
            let mut w = BufWriter::new(File::create_new(&to)?);
            // reading to the end checks the entry's CRC
            std::io::copy(&mut e, &mut w)
                .map_err(|err| invalid(format!("archive entry '{}' is damaged: {err}", rel.display())))?;
            w.flush()?;
        }
        let mut p = load(&staging)?;
        if !Path::new(&p.source.location).is_absolute() {
            let src = p.source_path(&staging)?;
            if !src.is_file() {
                return Err(invalid(format!(
                    "the archive has no {} for its source",
                    p.source.location
                )));
            }
            if std::fs::metadata(&src)?.len() != p.source.size || sha256_file(&src)? != p.source.sha256 {
                return Err(invalid(format!(
                    "the archived source {} does not match its recorded sha256; nothing was restored",
                    p.source.location
                )));
            }
        }
        if index.list()?.iter().any(|r| r.id == p.id) {
            p.id = Uuid::new_v4();
        }
        save(&staging, &p)?;
        put_in_place(&staging, dst)?;
        Ok(p)
    })?;
    index.upsert(&p, dst)?;
    Ok(p)
}
