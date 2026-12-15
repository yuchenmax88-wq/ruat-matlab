//! One-shot canvas integrity check and safe project publication. No worker
//! state, browser, auxiliary paths, or alternative model compiler.
use super::{request_body, save, save_new, to_stdout};
use crate::report::quote;
use ruat::{
    Result,
    engineering_project::{Asset, CanvasCheck, EngineeringProject, MAX_BYTES},
    graph_document::{DOCUMENT_LIMIT, GraphDocument, subsystem::codec::CanvasV2},
};
use std::{ffi::OsString, path::Path};

const FRAME_DIGITS: usize = 9;

fn split_frame(frame: &str) -> Result<(&str, &str)> {
    let (length, rest) = frame
        .split_once('\n')
        .ok_or("P_CANVAS_FRAME missing length")?;
    if length.is_empty()
        || length.len() > FRAME_DIGITS
        || (length.len() > 1 && length.starts_with('0'))
        || !length.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("P_CANVAS_FRAME expected canonical decimal byte length".into());
    }
    let length = length
        .parse::<usize>()
        .map_err(|_| "P_CANVAS_FRAME invalid byte length")?;
    if length > MAX_BYTES {
        return Err("P_CANVAS_FRAME envelope exceeds byte limit".into());
    }
    let (archive, canvas) = rest
        .split_at_checked(length)
        .ok_or("P_CANVAS_FRAME truncated envelope or invalid UTF-8 byte boundary")?;
    if canvas.is_empty() || canvas.len() > DOCUMENT_LIMIT {
        return Err("P_CANVAS_FRAME canvas is empty or exceeds byte limit".into());
    }
    Ok((archive, canvas))
}

fn check() -> Result<u8> {
    let project = EngineeringProject::open(&request_body(MAX_BYTES)?)?;
    let (status, code, detail, exit) = match project.canvas_check() {
        CanvasCheck::Absent => ("absent", None, None, 0),
        CanvasCheck::Matched => ("matched", None, None, 0),
        CanvasCheck::Opaque { reason } => ("opaque", Some("P_CANVAS_OPAQUE"), Some(reason), 2),
        CanvasCheck::InvalidGraph(issue) => (
            "invalid_graph",
            Some(issue.diagnostic.code),
            Some(issue.diagnostic.detail),
            2,
        ),
        CanvasCheck::Mismatch => (
            "mismatch",
            Some("P_CANVAS_MISMATCH"),
            Some("Stored canvas and executable model do not match.".into()),
            2,
        ),
    };
    let code = code.map_or_else(|| "null".into(), quote);
    let detail = detail.as_deref().map_or_else(|| "null".into(), quote);
    println!(
        r#"{{"schema":1,"operation":"canvas-check","status":"{status}","model":{},"code":{code},"detail":{detail}}}"#,
        quote(project.kind().name())
    );
    Ok(exit)
}

fn source() -> Result<u8> {
    let project = EngineeringProject::open(&request_body(MAX_BYTES)?)?;
    if project.hierarchy_source().is_some() {
        return Err("P_CANVAS_HIERARCHY_CLIENT this project needs a typed hierarchy client".into());
    }
    let response = match project.canvas_check() {
        CanvasCheck::Matched => {
            let raw = project
                .assets()
                .get(Asset::Canvas)
                .ok_or("P_CANVAS_SOURCE missing matched canvas")?;
            // The matched asset passed GraphDocument's own byte limit and
            // strict compilation. Keep its BOM, whitespace and IDs exactly.
            format!("ruat-canvas-source 1 stored\n{raw}")
        }
        CanvasCheck::Absent => {
            if project.graph().is_none() {
                return Err("P_CANVAS_MODEL a canvas requires a strict signal graph".into());
            }
            let draft = GraphDocument::import_graph(project.source())
                .map_err(|issue| format!("P_CANVAS_SOURCE cannot derive a canvas: {issue}"))?;
            // Strict export may exceed its budget after canonicalization, even
            // if the original source fit. Never open a lossy or invalid draft.
            draft.export_graph().map_err(|issue| {
                format!("P_CANVAS_SOURCE cannot derive an executable canvas: {issue}")
            })?;
            format!("ruat-canvas-source 1 derived\n{}", draft.encode())
        }
        CanvasCheck::Opaque { reason } => return Err(format!("P_CANVAS_OPAQUE {reason}")),
        CanvasCheck::InvalidGraph(issue) => return Err(format!("P_CANVAS_INVALID_GRAPH {issue}")),
        CanvasCheck::Mismatch => {
            return Err("P_CANVAS_MISMATCH stored canvas and model differ".into());
        }
    };
    to_stdout(response.as_bytes())
}

fn save_project(tail: &[OsString]) -> Result<u8> {
    let (dest, detach) = match tail {
        [dest] => (Path::new(dest), false),
        [dest, flag] if flag == "--detach-reference" => (Path::new(dest), true),
        _ => {
            return Err(
                "usage: workbench session-canvas-save NEW.ruaw [--detach-reference]".into(),
            );
        }
    };
    if !dest
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ruaw"))
    {
        return Err("P_CANVAS_DESTINATION expected a new .ruaw file".into());
    }

    let frame = request_body(MAX_BYTES + DOCUMENT_LIMIT + FRAME_DIGITS + 1)?;
    let (archive, text) = split_frame(&frame)?;
    let canvas = GraphDocument::parse(text)?;
    let project = if archive.is_empty() {
        if detach {
            return Err("P_CANVAS_REFERENCE a new project has no reference to detach".into());
        }
        EngineeringProject::from_canvas(&canvas)?
    } else {
        // An invalid/non-matching attachment never falls back to a new project.
        EngineeringProject::open(archive)?.with_canvas(&canvas, detach)?
    };
    save(&project, dest)
}

fn hierarchy_source() -> Result<u8> {
    let project = EngineeringProject::open(&request_body(MAX_BYTES)?)?;
    let raw = project
        .hierarchy_source()
        .ok_or("P_CANVAS_HIERARCHY_SOURCE expected an attached typed hierarchy")?;
    to_stdout(format!("ruat-hierarchy-source 1 stored\n{raw}").as_bytes())
}

fn hierarchy_save(tail: &[OsString]) -> Result<u8> {
    let (dest, detach) = match tail {
        [dest] => (Path::new(dest), false),
        [dest, flag] if flag == "--detach-reference" => (Path::new(dest), true),
        _ => {
            return Err(
                "usage: workbench session-hierarchy-save NEW.ruaw [--detach-reference]".into(),
            );
        }
    };
    if !dest
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ruaw"))
    {
        return Err("P_CANVAS_DESTINATION expected a new .ruaw file".into());
    }

    let frame = request_body(MAX_BYTES + DOCUMENT_LIMIT + FRAME_DIGITS + 1)?;
    let (archive, raw) = split_frame(&frame)?;
    let old = if archive.is_empty() {
        if detach {
            return Err("P_CANVAS_REFERENCE a new project has no reference to detach".into());
        }
        None
    } else {
        Some(EngineeringProject::open(archive)?)
    };
    let canvas = CanvasV2::decode(raw.as_bytes()).map_err(|e| format!("P_CANVAS_HIERARCHY {e}"))?;
    let project = match old {
        Some(project) => project.with_hierarchy(&canvas, detach)?,
        None => EngineeringProject::from_hierarchy(&canvas)?,
    };
    save(&project, dest)
}

fn save_draft(tail: &[OsString]) -> Result<u8> {
    let [target] = tail else {
        return Err("usage: workbench session-canvas-draft NEW.canvas".into());
    };
    let target = Path::new(target);
    if !target
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("canvas"))
    {
        return Err("P_CANVAS_DESTINATION expected a new .canvas file".into());
    }
    let raw = request_body(DOCUMENT_LIMIT)?;
    // A canvas may be incomplete or unexecutable. Check the document's
    // structure only, retain the exact validated bytes, and never fall back
    // to importing an executable .graph.
    GraphDocument::parse(&raw)?;
    save_new(target, raw.as_bytes())?;
    println!(
        r#"{{"schema":1,"operation":"canvas-draft-save","status":"draft_saved","format":"ruat-graph-document 1","bytes":{}}}"#,
        raw.len()
    );
    Ok(0)
}

pub(super) fn execute(action: &str, tail: &[OsString]) -> Result<u8> {
    match (action, tail) {
        ("session-hierarchy-source", []) => hierarchy_source(),
        ("session-hierarchy-save", tail) => hierarchy_save(tail),
        ("session-canvas-check", []) => check(),
        ("session-canvas-source", []) => source(),
        ("session-canvas-save", tail) => save_project(tail),
        ("session-canvas-draft", tail) => save_draft(tail),
        _ => Err("invalid workbench canvas command or arguments".into()),
    }
}
