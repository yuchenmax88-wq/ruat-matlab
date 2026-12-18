#[path = "workbench_canvas.rs"]
mod canvas;
#[path = "workbench_contour.rs"]
mod contour;
#[path = "workbench_gain.rs"]
mod gain;
#[path = "workbench_graph_debug.rs"]
mod graph_debug;
#[path = "workbench_live_canvas.rs"]
mod live_canvas;
#[path = "workbench_science_processing.rs"]
mod processing;
#[path = "workbench_science.rs"]
mod science;
#[path = "workbench_science_series.rs"]
mod series;
pub(crate) use science::{execute_categories, execute_histogram, execute_scatter};
#[path = "workbench_script.rs"]
mod script;
#[path = "engineering_project/storage.rs"]
mod storage;
#[path = "engineering_project/workspace_view.rs"]
mod workspace_view;
use crate::report;
use ruat::{
    Result,
    engineering_project::{Asset, EngineeringProject, HEADER, MAX_BYTES, SourceAssets},
};
use std::{
    ffi::OsString,
    io::{Read, Write},
    path::Path,
};
use storage::read;
pub(crate) use storage::save_new;

const HELP: &str = "ruat workbench inspect FILE [CATALOG]\nruat workbench source FILE [CATALOG]\nruat workbench snapshot FILE [CATALOG]\nruat workbench run FILE [NEW_DIR]\nruat workbench run-legacy MODEL CATALOG [NEW_DIR]\nruat workbench pack MODEL NEW_PROJECT [--catalog PATH] [--workspace PATH] [--reference PATH --evidence PATH] [--view PATH] [--canvas PATH]\nruat workbench save-as FILE NEW_PROJECT\nruat workbench save-edit FILE NEW_PROJECT [--catalog PATH] [--detach-reference]  # edited UTF-8 model from stdin\nruat workbench session-canvas-check  # .ruaw envelope on stdin\nruat workbench session-canvas-source  # .ruaw envelope in; framed UTF-8 canvas out\nruat workbench session-canvas-save NEW.ruaw [--detach-reference]  # byte length, LF, envelope, then canvas on stdin; 0 LF for a new project\nruat workbench session-canvas-draft NEW.canvas  # raw UTF-8 draft on stdin, structure only\nruat workbench session-hierarchy-source  # checked v2 Canvas inside .ruaw on stdin\nruat workbench session-hierarchy-save NEW.ruaw [--detach-reference]  # byte length, LF, old envelope, then v2 Canvas on stdin; 0 LF for a new project\nruat workbench live-canvas  # one local worker; ruat-canvas/1 ID LENGTH then UTF-8 payload on stdin";

fn open(file: &Path, catalog: Option<&Path>) -> Result<EngineeringProject> {
    let data = read(file, MAX_BYTES)?;
    if data.starts_with("ruat-workbench") {
        if catalog.is_some() {
            return Err("cannot replace catalog in an existing envelope".into());
        }
        EngineeringProject::open(&data)
    } else {
        let mut assets = SourceAssets::new(data)?;
        if let Some(path) = catalog {
            assets.insert(Asset::Catalog, read(path, Asset::Catalog.limit())?)?;
        }
        EngineeringProject::compile(assets)
    }
}
fn run(project: &EngineeringProject, out: Option<&Path>) -> Result<u8> {
    let sim = project.run()?;
    let summary = sim.json();
    if let Some(dir) = out {
        std::fs::create_dir(dir)
            .map_err(|e| format!("need a new export directory at {}: {e}", dir.display()))?;
        save_new(&dir.join("waveforms.csv"), sim.waves.csv().as_bytes())?;
        save_new(&dir.join("result.json"), summary.as_bytes())?;
    }
    println!("{summary}");
    Ok(sim.exit())
}

fn to_stdout(bytes: &[u8]) -> Result<u8> {
    std::io::stdout()
        .lock()
        .write_all(bytes)
        .map_err(|e| e.to_string())?;
    Ok(0)
}

fn pack(model: &Path, dest: &Path, options: &[OsString]) -> Result<u8> {
    let (pairs, remainder) = options.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err("expected asset option followed by path".into());
    }
    let mut assets = SourceAssets::new(read(model, Asset::Model.limit())?)?;
    for pair in pairs {
        let opt = pair[0]
            .to_str()
            .and_then(|s| s.strip_prefix("--"))
            .ok_or("invalid asset option")?;
        let a = Asset::parse(opt)?;
        if a == Asset::Model {
            return Err("cannot supply a second model".into());
        }
        assets.insert(a, read(Path::new(&pair[1]), a.limit())?)?;
    }
    save(&EngineeringProject::compile(assets)?, dest)
}
fn save(project: &EngineeringProject, out: &Path) -> Result<u8> {
    save_new(out, project.encode().as_bytes())?;
    println!(
        r#"{{"schema":1,"status":"saved","format":{},"model":{}}}"#,
        report::quote(HEADER),
        report::quote(project.kind().name())
    );
    Ok(0)
}
fn request_body(limit: usize) -> Result<String> {
    let mut raw = Vec::new();
    std::io::stdin()
        .lock()
        .take(limit as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() > limit {
        return Err("workbench request exceeds byte limit".into());
    }
    String::from_utf8(raw).map_err(|_| "workbench request must be UTF-8".into())
}

fn session(action: &str, tail: &[OsString]) -> Result<u8> {
    let edited = matches!(
        action,
        "session-edit" | "session-check" | "session-gains" | "session-gain-edit"
    );
    let input = request_body(MAX_BYTES + if edited { Asset::Model.limit() + 16 } else { 0 })?;
    let (archive, source) = if edited {
        let (n, rest) = input.split_once('\n').ok_or("missing session frame")?;
        let len = n
            .parse::<usize>()
            .map_err(|_| "invalid session byte count")?;
        if len > MAX_BYTES {
            return Err("session envelope exceeds byte limit".into());
        }
        let a = rest.get(..len).ok_or("truncated session frame")?;
        (a, Some(&rest[len..]))
    } else {
        (input.as_str(), None)
    };
    let p = EngineeringProject::open(archive)?;
    match (action, tail) {
        ("session-inspect", []) => {
            println!("{}", p.inspection());
            Ok(0)
        }
        ("session-source", []) => to_stdout(p.source().as_bytes()),
        ("session-source-framed", []) => {
            if p.hierarchy_source().is_some() {
                return Err(
                    "P_CANVAS_HIERARCHY_CLIENT this project needs a typed hierarchy client".into(),
                );
            }
            // Keep a source BOM off the start of stdout, where a Windows
            // process text reader may consume it as a transport marker.
            to_stdout(format!("ruat-source 1\n{}", p.source()).as_bytes())
        }
        ("session-bindings", [offset]) => {
            let offset = offset
                .to_str()
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or("invalid input page offset")?;
            println!("{}", p.binding_page(offset)?);
            Ok(0)
        }
        ("session-gains" | "session-gain-edit", args) => {
            gain::execute(&p, action, args, source.ok_or("missing gain source draft")?)
        }
        ("session-workspace", args) => workspace_view::query(&p, args),
        ("session-workspace-preview", args) => workspace_view::preview(&p, args),
        ("session-workspace-stage", [patch, command]) => workspace_view::query(
            &workspace_view::edit(&p, patch)?,
            std::slice::from_ref(command),
        ),
        ("session-workspace-save", [dest, patch]) => {
            save(&workspace_view::edit(&p, patch)?, Path::new(dest))
        }
        ("session-save", [dest]) => save(&p, Path::new(dest)),
        ("session-run", optional) if optional.len() <= 1 => {
            run(&p, optional.first().map(Path::new))
        }
        ("session-check", []) => {
            let data = source.ok_or("missing edited source")?;
            match p.check_draft(data) {
                Ok(()) => {
                    println!(
                        r#"{{"schema":1,"operation":"draft-check","status":"ok","diagnostic":null}}"#
                    );
                    Ok(0)
                }
                Err(issue) => {
                    let optional = |value: Option<usize>| {
                        value.map_or_else(|| "null".into(), |n| n.to_string())
                    };
                    println!(
                        r#"{{"schema":1,"operation":"draft-check","status":"invalid","diagnostic":{{"code":{},"line":{},"column":{},"message":{}}}}}"#,
                        report::quote(issue.code),
                        optional(issue.line),
                        optional(issue.column),
                        report::quote(&issue.detail)
                    );
                    Ok(2)
                }
            }
        }
        ("session-edit", [dest, flag @ ..])
            if flag.is_empty() || (flag.len() == 1 && flag[0] == "--detach-reference") =>
        {
            let data = source.ok_or("missing edited source")?;
            if data.len() > Asset::Model.limit() {
                return Err("edited model exceeds byte limit".into());
            }
            save(
                &p.with_source(data.to_owned(), !flag.is_empty())?,
                Path::new(dest),
            )
        }
        _ => Err("invalid workbench session command".into()),
    }
}
pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let action = args.get(1).and_then(|s| s.to_str()).unwrap_or("help");
    let tail = &args[2.min(args.len())..];
    if action == "live-graph" && tail.is_empty() {
        return graph_debug::execute();
    }
    if action == "science-fiber-contour" {
        return contour::execute(tail);
    }
    if action == "science-categories" {
        return execute_categories(tail, true);
    }
    if action == "science-histogram" {
        return execute_histogram(tail, true);
    }
    if action == "science-scatter" {
        return execute_scatter(tail, true);
    }
    if action == "science-columns" {
        return science::inspect_mapped(tail);
    }
    if action == "science-frozen-csv" || action == "science-frozen-mapped" {
        return science::execute_frozen(tail, action == "science-frozen-mapped");
    }
    if action == "science-mapped" {
        return science::execute_mapped(tail);
    }
    if action == "science-data" {
        return science::execute(tail);
    }
    if action == "science-xlsx-projection" {
        return science::execute_xlsx_projection(tail);
    }
    if matches!(
        action,
        "science-project-stage"
            | "science-project-save"
            | "science-project-open"
            | "science-project-preview"
    ) {
        return science::execute_legacy_project(action, tail);
    }
    if action == "science-series-process" {
        return series::execute(tail);
    }
    if action == "science-project-process" {
        return processing::execute(tail);
    }
    if action == "science-legacy" {
        return science::execute_legacy(tail);
    }
    if matches!(
        action,
        "session-canvas-check"
            | "session-hierarchy-source"
            | "session-hierarchy-save"
            | "session-canvas-source"
            | "session-canvas-save"
            | "session-canvas-draft"
    ) {
        return canvas::execute(action, tail);
    }
    if action == "live-canvas" {
        return Ok(live_canvas::execute(tail));
    }
    if matches!(action, "session-script-run" | "session-script-save") {
        return script::execute(action, tail);
    }
    if action.starts_with("session-") {
        return session(action, tail);
    }
    match (action, tail) {
        ("help" | "--help", []) => {
            println!("{HELP}");
            Ok(0)
        }
        ("snapshot", [path, optional @ ..]) if optional.len() <= 1 => to_stdout(
            open(Path::new(path), optional.first().map(Path::new))?
                .encode()
                .as_bytes(),
        ),
        ("inspect" | "source", [path, optional @ ..]) if optional.len() <= 1 => {
            let p = open(Path::new(path), optional.first().map(Path::new))?;
            if action == "source" {
                to_stdout(p.source().as_bytes())
            } else {
                println!("{}", p.inspection());
                Ok(0)
            }
        }
        ("pack", [model, out, opts @ ..]) => pack(Path::new(model), Path::new(out), opts),
        ("save-as", [file, out]) => save(&open(Path::new(file), None)?, Path::new(out)),
        ("save-edit", [file, out, flags @ ..]) => {
            let mut remaining = flags.iter();
            let mut catalog = None;
            let mut detached = false;
            while let Some(flag) = remaining.next() {
                match flag.to_str() {
                    Some("--catalog") if catalog.is_none() => {
                        catalog = Some(Path::new(remaining.next().ok_or("missing catalog path")?))
                    }
                    Some("--detach-reference") if !detached => detached = true,
                    _ => return Err("invalid or repeated save-edit option".into()),
                }
            }
            let mut raw = Vec::new();
            std::io::stdin()
                .lock()
                .take(Asset::Model.limit() as u64 + 1)
                .read_to_end(&mut raw)
                .map_err(|e| e.to_string())?;
            if raw.len() > Asset::Model.limit() {
                return Err("edited model exceeds byte limit".into());
            }
            let source = String::from_utf8(raw).map_err(|_| "edited model must be UTF-8")?;
            let project = open(Path::new(file), catalog)?.with_source(source, detached)?;
            save(&project, Path::new(out))
        }
        ("run", [file, optional @ ..]) if optional.len() <= 1 => run(
            &open(Path::new(file), None)?,
            optional.first().map(Path::new),
        ),
        ("run-legacy", [file, catalog, optional @ ..]) if optional.len() <= 1 => run(
            &open(Path::new(file), Some(Path::new(catalog)))?,
            optional.first().map(Path::new),
        ),
        _ => Err(format!(
            "invalid workbench command; see workbench help\n{HELP}"
        )),
    }
}
