//! Explicit new-only publication for bounded physics results.
use ruat::{
    Result,
    physics::{PHYSICS_LIMIT, Physics},
};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

fn safe_parent(path: &Path) -> Result<PathBuf> {
    let root = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("P_OUTPUT {e}"))?
            .join(path)
    };
    if root.components().any(|c| c == Component::ParentDir) {
        return Err("P_OUTPUT parent traversal is not a new local destination".into());
    }
    #[cfg(windows)]
    if matches!(root.components().next(),
        Some(Component::Prefix(p)) if !matches!(p.kind(), std::path::Prefix::Disk(_)))
    {
        return Err("P_OUTPUT expected an ordinary Windows disk path".into());
    }
    for ancestor in root.ancestors() {
        let m = fs::symlink_metadata(ancestor)
            .map_err(|e| format!("P_OUTPUT {}: {e}", ancestor.display()))?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return Err("P_OUTPUT redirected directory refused".into());
            }
        }
        if !m.is_dir() || m.file_type().is_symlink() {
            return Err("P_OUTPUT expected ordinary parent directory".into());
        }
    }
    Ok(root)
}

fn stage_dir(parent: &Path) -> Result<PathBuf> {
    for _ in 0..32 {
        let ticket = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
        let stage = parent.join(format!(
            ".ruat-physics-stage-{}-{ticket}",
            std::process::id()
        ));
        let mut dir = fs::DirBuilder::new();
        dir.recursive(false);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
        match dir.create(&stage) {
            Ok(()) => return Ok(stage),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("P_OUTPUT could not reserve output staging: {e}")),
        }
    }
    Err("P_OUTPUT no staging name available".into())
}

fn publish(path: &Path, files: &[(&str, &[u8])]) -> Result<()> {
    let name = path
        .file_name()
        .ok_or("P_OUTPUT expected a new directory name")?;
    if name
        .to_string_lossy()
        .to_ascii_lowercase()
        .starts_with(".ruat-physics-stage-")
    {
        return Err("P_OUTPUT reserved staging name".into());
    }
    let root = safe_parent(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let out = root.join(name);
    match fs::symlink_metadata(&out) {
        Ok(_) => return Err("P_OUTPUT destination exists; nothing overwritten".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(format!("P_OUTPUT destination lookup: {e}")),
    }
    let reserve = stage_dir(&root)?;
    let mut staged = Vec::with_capacity(files.len());
    let mut linked = Vec::with_capacity(files.len());
    let mut reserved = false;
    let result = (|| -> io::Result<()> {
        for &(name, bytes) in files {
            let temp = reserve.join(name);
            let mut file = File::create_new(&temp)?;
            staged.push(temp);
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        // No overwrite and no copy fallback. result.json is the last
        // completion marker, not a promise of parent-directory durability.
        fs::create_dir(&out)?;
        reserved = true;
        for (&(name, _), f) in files.iter().zip(&staged) {
            let dest = out.join(name);
            fs::hard_link(f, &dest)?;
            linked.push(dest);
        }
        Ok(())
    })();
    if result.is_err() && reserved {
        for f in linked.iter().rev() {
            let _ = fs::remove_file(f);
        }
        let _ = fs::remove_dir(&out);
    }
    for f in staged.iter().rev() {
        let _ = fs::remove_file(f);
    }
    let _ = fs::remove_dir(&reserve);
    result.map_err(|e| format!("P_OUTPUT cannot publish complete new results: {e}"))
}

pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let [_, input, remaining @ ..] = args else {
        return Err("physics FILE [NEW_OUTPUT_DIR]".into());
    };
    if remaining.len() > 1 || input == OsStr::new("--") {
        return Err("physics FILE [NEW_OUTPUT_DIR]".into());
    }
    let text = super::read(Path::new(input), PHYSICS_LIMIT as u64)?;
    let run = Physics::parse(&text)?.simulate()?;
    if let [out] = remaining {
        let csv = run.waves.csv();
        publish(
            Path::new(out),
            &[
                ("waveforms.csv", csv.as_bytes()),
                ("audit.csv", run.audit_csv().as_bytes()),
                ("result.json", run.json().as_bytes()),
            ],
        )?;
    }
    println!("{}", run.json());
    Ok(3)
}
