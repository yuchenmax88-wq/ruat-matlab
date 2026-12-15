//! Explicit staging, save-as, and reopen for a bounded scientific project.
//! Intended as a private child of workbench_legacy_science.rs.
//!
//! stage: file -> {project bytes, legacy preview}; save: *project bytes* only
//! (not the whole stage reply and not the preview). open: path -> same framed
//! result; preview: project bytes -> identical legacy JSON.
//! A stage response contains raw selected data. Do not log it or send it
//! outside the explicit local workflow. A write always needs a new .rusp name.
use super::{options, write_preview};
use ruat::{
    Result,
    data::{ScienceCapture, ScienceCaptureOptions},
    engineering_project::{MAX_SCIENCE_PROJECT_BYTES, ScienceProject},
};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path},
};

const STAGE_HEADER: &str = "ruat-science-stage 1";
const PROJECT_EXT: &str = "rusp";
const PREVIEW_MAX: usize = 8 * 1024 * 1024;

const STAGE_USAGE: &str = "science-project-stage ABS.csv FIRST LAST OFFSET UNIT --include-original-selection [--gap SEC] [--range LOW HIGH] [--engineering ABS.ruaw]; includes original CSV headers (A1..A3 too) and selected rows; optional .ruaw is retained unredacted";

struct PreviewBytes(Vec<u8>);

impl Write for PreviewBytes {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.len() > PREVIEW_MAX - self.0.len() {
            return Err(io::Error::other("science preview packet exceeds bounds"));
        }
        self.0.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn preview(project: &ScienceProject<'_>) -> Result<Vec<u8>> {
    let capture = project.capture();
    let (fiber, projected) = capture.replay()?;
    let times = fiber.observations().len();
    if projected.times_s.len() != times
        || fiber.timestamp_sources().len() != times
        || projected.series.len() != fiber.channels().len()
        || projected.series.iter().any(|s| {
            s.source_row.is_none()
                || s.cells.len() != times
                || s.cells.iter().any(|cell| {
                    !cell.has_source_row || cell.origin == ruat::data::Origin::Unsampled
                })
        })
    {
        return Err(
            "P_SCIENCE_PROJECT_OUTPUT projection differs from the frozen source grid".into(),
        );
    }
    let opts = capture.options();
    let mut json = PreviewBytes(Vec::new());
    write_preview(
        &fiber,
        &projected,
        opts.first_row,
        opts.last_row,
        opts.default_offset.unwrap_or("source"),
        opts.projection,
        &mut json,
    )
    .map_err(|e| format!("P_SCIENCE_PROJECT_OUTPUT {e}"))?;
    Ok(json.0)
}

fn emit_packet(project_bytes: &[u8], project: &ScienceProject<'_>) -> Result<u8> {
    // Finish validation and preview generation before any output. A stdout
    // I/O failure (e.g. broken pipe) cannot publish a project onto disk.
    let json = preview(project)?;
    let mut out = io::stdout().lock();
    let prefix = format!(
        "{STAGE_HEADER}\nproject {}\npreview {}\n\n",
        project_bytes.len(),
        json.len(),
    );
    out.write_all(prefix.as_bytes())
        .and_then(|()| out.write_all(project_bytes))
        .and_then(|()| out.write_all(&json))
        .and_then(|()| out.flush())
        .map_err(|e| format!("P_SCIENCE_PROJECT_OUTPUT {e}"))?;
    Ok(0)
}

fn valid_option(arg: &OsString) -> Result<()> {
    let text = arg
        .to_str()
        .ok_or("P_SCIENCE_PROJECT_OPTIONS expected UTF-8 decimal")?;
    let value = text
        .parse::<f64>()
        .ok()
        .filter(|p| p.is_finite())
        .ok_or("P_SCIENCE_PROJECT_OPTIONS expected finite decimal")?;
    let significant = text.split(['e', 'E']).next().unwrap_or("");
    if value == 0.0 && significant.bytes().any(|c| (b'1'..=b'9').contains(&c)) {
        return Err("P_SCIENCE_PROJECT_OPTIONS nonzero decimal underflows to zero".into());
    }
    Ok(())
}

fn stage(tail: &[OsString]) -> Result<u8> {
    let [path, first, last, zone, unit, include, rest @ ..] = tail else {
        return Err(STAGE_USAGE.into());
    };
    if include != "--include-original-selection" {
        return Err(STAGE_USAGE.into());
    }
    let mut rest = rest;
    let o_start = rest;
    if let [flag, gap, after @ ..] = rest
        && flag == "--gap"
    {
        valid_option(gap)?;
        rest = after;
    }
    if let [flag, min, max, after @ ..] = rest
        && flag == "--range"
    {
        valid_option(min)?;
        valid_option(max)?;
        rest = after;
    }
    let parsed = options(&o_start[..o_start.len() - rest.len()])?;
    let attachment = match rest {
        [] => None,
        [flag, path] if flag == "--engineering" => Some(Path::new(path)),
        _ => return Err(STAGE_USAGE.into()),
    };
    let row = |x: &OsString| {
        x.to_str()
            .filter(|n| {
                !n.is_empty()
                    && n.len() <= 5
                    && !n.starts_with('0')
                    && n.bytes().all(|b| b.is_ascii_digit())
            })
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or("P_SCIENCE_PROJECT_OPTIONS expected a canonical positive row")
    };
    let zone = zone
        .to_str()
        .ok_or("P_SCIENCE_PROJECT_OPTIONS invalid offset")?;
    let unit = unit
        .to_str()
        .ok_or("P_SCIENCE_PROJECT_OPTIONS invalid unit")?;
    let first_row = row(first)?;
    let last_row = row(last)?;
    let path = Path::new(path);
    validate_explicit_path(path, "csv", false)?;
    if let Some(path) = attachment {
        validate_explicit_path(path, "ruaw", false)?;
    }
    // One explicit source handle, no history, no path stored, no second
    // visit from save. Once captured, only the immutable bytes are used.
    let source = super::super::local_csv(path)?;
    let captured = ScienceCapture::capture(
        &source,
        ScienceCaptureOptions {
            first_row,
            last_row,
            default_offset: (zone != "source").then_some(zone),
            unit,
            projection: parsed,
        },
    )?;
    drop(source);
    let old = attachment
        .map(|path| local_read(path, "ruaw", MAX_SCIENCE_PROJECT_BYTES))
        .transpose()?;
    let project = ScienceProject::from_capture(captured, old.as_deref())?;
    let data = project.encode()?;
    emit_packet(&data, &project)
}

fn bounded(input: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    input
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("P_SCIENCE_PROJECT_IO {e}"))?;
    if data.len() > limit {
        return Err("P_SCIENCE_PROJECT_LIMIT input exceeds its byte budget".into());
    }
    Ok(data)
}

// Explicit absolute paths only. Windows uses a disk prefix, denies UNC and
// all redirected/reparse components, and denies common reserved device/ADS
// names. This check is not by itself proof that a Windows drive letter is
// not mapped to a remote filesystem. Native callers should enforce a local
// drive with DriveInfo too; the acceptance fixture is a local synthetic Temp.
fn validate_explicit_path(path: &Path, extension: &str, new: bool) -> Result<()> {
    if !path.is_absolute()
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        return Err(format!(
            "P_SCIENCE_PROJECT_PATH expected an explicit absolute .{extension} path"
        ));
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        {
            return Err("P_SCIENCE_PROJECT_PATH no network or device-prefix path".into());
        }
        for part in path.components().filter_map(|component| match component {
            Component::Normal(name) => Some(name),
            _ => None,
        }) {
            let name = part
                .to_str()
                .ok_or("P_SCIENCE_PROJECT_PATH expected Unicode path")?;
            if name.ends_with(['.', ' ']) || name.contains([':', '*', '?', '"', '<', '>', '|']) {
                return Err("P_SCIENCE_PROJECT_PATH ambiguous Windows path component".into());
            }
            let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
            let serial = (base.starts_with("COM") || base.starts_with("LPT"))
                && base.get(3..).is_some_and(|s| {
                    matches!(
                        s,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                });
            if serial
                || matches!(
                    base.as_str(),
                    "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
                )
            {
                return Err("P_SCIENCE_PROJECT_PATH reserved Windows path component".into());
            }
        }
    }
    if new {
        match fs::symlink_metadata(path) {
            Ok(_) => return Err("P_SCIENCE_PROJECT_PATH destination already exists".into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("P_SCIENCE_PROJECT_PATH {e}")),
        }
    }
    for p in path.ancestors().skip(if new { 1 } else { 0 }) {
        if p.as_os_str().is_empty() {
            continue;
        }
        let meta = fs::symlink_metadata(p).map_err(|e| format!("P_SCIENCE_PROJECT_PATH {e}"))?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("P_SCIENCE_PROJECT_PATH redirected path component".into());
            }
        }
        if meta.file_type().is_symlink()
            || (p != path && !meta.is_dir())
            || (p == path && !meta.is_file())
        {
            return Err(
                "P_SCIENCE_PROJECT_PATH expected regular file and directory components".into(),
            );
        }
    }
    Ok(())
}

fn local_read(path: &Path, ext: &str, limit: usize) -> Result<Vec<u8>> {
    validate_explicit_path(path, ext, false)?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(1);
    }
    let file: File = opts
        .open(path)
        .map_err(|e| format!("P_SCIENCE_PROJECT_IO {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("P_SCIENCE_PROJECT_IO {e}"))?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err("P_SCIENCE_PROJECT_LIMIT expected a file under the input budget".into());
    }
    bounded(file, limit)
}

pub(super) fn execute(action: &str, tail: &[OsString]) -> Result<u8> {
    match (action, tail) {
        ("science-project-stage", args) => stage(args),
        ("science-project-open", [path]) => {
            let packet = local_read(Path::new(path), PROJECT_EXT, MAX_SCIENCE_PROJECT_BYTES)?;
            let project = ScienceProject::decode(&packet)?;
            emit_packet(&packet, &project)
        }
        ("science-project-preview", []) => {
            let packet = bounded(io::stdin().lock(), MAX_SCIENCE_PROJECT_BYTES)?;
            let project = ScienceProject::decode(&packet)?;
            io::stdout().lock().write_all(&preview(&project)?)
                .map_err(|e| format!("P_SCIENCE_PROJECT_OUTPUT {e}"))?;
            Ok(0)
        }
        ("science-project-save", [dest, confirm]) if confirm == "--confirm-original-selection" => {
            let path = Path::new(dest);
            validate_explicit_path(path, PROJECT_EXT, true)?;
            let packet = bounded(io::stdin().lock(), MAX_SCIENCE_PROJECT_BYTES)?;
            ScienceProject::decode(&packet)?;
            super::super::super::save_new(path, &packet)?;
            println!(r#"{{"schema":1,"status":"saved","format":"ruat-science-project 1"}}"#);
            Ok(0)
        }
        _ => Err("expected stage, open ABS.rusp, preview on stdin, or save ABS_NEW.rusp --confirm-original-selection on stdin".into()),
    }
}
