//! File adapter used by the CLI, not by the calculation library.
use ruat::Result;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

pub fn read(path: &Path, limit: usize) -> Result<String> {
    let mut raw = Vec::new();
    File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut raw))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if raw.len() > limit {
        return Err(format!("{}: input exceeds byte limit", path.display()));
    }
    String::from_utf8(raw).map_err(|_| format!("{}: expected UTF-8", path.display()))
}

static SEQ: AtomicU64 = AtomicU64::new(0);
/// Publish a complete new name without clobbering an existing destination.
/// Both paths are siblings on the same filesystem. Unsupported hard links
/// fail closed instead of falling back to a potentially partial copy.
pub fn save_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path.file_name().ok_or("missing output file name")?;
    if name
        .to_string_lossy()
        .to_ascii_lowercase()
        .starts_with(".ruat-stage-")
    {
        return Err("reserved staging file name".into());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    for _ in 0..32 {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let stage = parent.join(format!(".ruat-stage-{}-{seq}.tmp", std::process::id()));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&stage) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: creating staging file: {e}", path.display())),
        };
        let staged = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let commit = staged.and_then(|()| fs::hard_link(&stage, path));
        // On power loss an orphan may remain. Only this invocation's own
        // stage is ever removed, never a target name or any other stage.
        let _ = fs::remove_file(stage);
        return commit.map_err(|e|format!("{}: safe save refused (needs a new destination on a hard-link-capable filesystem): {e}",path.display()));
    }
    Err("could not reserve a staging file; original unaffected".into())
}
