//! Output paths that would modify originals are refused (spec §14).
use crate::format::Project;
use rs_core::{Error, Result};
use std::path::Path;

/// `path` made absolute with `.`/`..` removed and the longest existing prefix canonicalized
/// (symlinks resolved), so two spellings of one file compare equal.
fn resolve(path: &Path) -> Result<std::path::PathBuf> {
    use std::path::{Component, PathBuf};
    let mut lex = PathBuf::new();
    for c in std::path::absolute(path)?.components() {
        match c {
            Component::ParentDir => {
                lex.pop();
            }
            Component::CurDir => {}
            other => lex.push(other),
        }
    }
    let mut rest = Vec::new();
    let mut base = lex.as_path();
    loop {
        if let Ok(c) = base.canonicalize() {
            let mut out = c;
            out.extend(rest.iter().rev());
            return Ok(out);
        }
        match (base.file_name(), base.parent()) {
            (Some(n), Some(p)) => {
                rest.push(n.to_os_string());
                base = p;
            }
            _ => return Ok(lex),
        }
    }
}

/// Refuse an output path that is the project's original media or lies inside `sessions/`
/// (spec §14: originals and captures are never modified).
/// Network outputs are refused like network sources ([`rs_core::paths::check_local`]).
pub fn guard_output(p: &Project, dir: &Path, out: &Path) -> Result<()> {
    rs_core::paths::check_local(out)?;
    let target = resolve(out)?;
    let src = resolve(&p.source_path(dir)?)?;
    let sessions = resolve(&dir.join("sessions"))?;
    if target == src {
        return Err(Error::InvalidInput(format!(
            "{} is the project's original video; choose another output",
            out.display()
        )));
    }
    if target.starts_with(&sessions) {
        return Err(Error::InvalidInput(format!(
            "{} is inside the recorded sessions; choose another output",
            out.display()
        )));
    }
    Ok(())
}
