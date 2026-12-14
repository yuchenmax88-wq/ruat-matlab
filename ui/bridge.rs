//! Adapter for the optional offline build. No binary runtime dependencies.
//! JS only reads/writes the exchanged buffers between synchronous calls.
//! The three exports have unique ruat_ names in this standalone WASM module.
use ruat::{Catalog, Matrix, Model, Project, Result, Workspace, report};
use std::cell::RefCell;
thread_local! {
    static BYTES:RefCell<Vec<u8>>=const{ RefCell::new(Vec::new()) };
}

fn compute(src: &str) -> Result<String> {
    let (source, input) = src.split_once('\0').ok_or("missing input delimiter")?;
    let header = input.trim_start_matches('\u{feff}').lines().next();
    let mut project = None;
    let mut ws = match header {
        Some("ruat 2") => {
            let p = Project::parse(input)?;
            let ws = p.workspace().cloned().unwrap_or_default();
            project = Some(p);
            ws
        }
        Some("ruat-workspace 1" | "ruat-workspace 2") => Workspace::parse(input)?,
        _ => {
            let mut ws = Workspace::default();
            if !input.is_empty() {
                ws.insert("data", Matrix::from_csv(input)?)?;
            }
            ws
        }
    };
    let restored =
        project.is_some() || matches!(header, Some("ruat-workspace 1" | "ruat-workspace 2"));
    if !restored || !source.trim().is_empty() {
        ws.eval(source)?;
    }
    let run = if let Some(p) = &project {
        Some(p.run()?)
    } else if !restored && ws.variables().contains_key("Rfit") {
        let mut db = Catalog::parse(include_str!("../data/catalog.tsv"))?;
        ws.bind(&mut db, "R1k", "Rfit")?;
        Some(Model::parse(&db, include_str!("../projects/rc.ruat"))?.run()?)
    } else {
        None
    };
    let (simulation, waveform) = if let Some(run) = run {
        if run.samples * run.traces.len() > 250_000 {
            return Err("请用命令行导出超过 25 万个数据点的波形".into());
        }
        (report::json(&run), report::quote(&report::csv(&run)))
    } else {
        ("null".to_string(), "null".to_string())
    };
    let snapshot = report::quote(&ws.encode());
    let variables = ws.json();
    let updated = project.map_or_else(
        || "null".to_string(),
        |p| report::quote(&p.with_workspace(ws).encode()),
    );
    Ok(format!(
        r#"{{"workspace":{variables},"simulation":{simulation},"waveform":{waveform},"snapshot":{snapshot},"project":{updated}}}"#
    ))
}

// SAFETY: symbols are prefixed and the adapter is the sole exporter.
#[unsafe(no_mangle)]
pub extern "C" fn ruat_input(n: usize) -> usize {
    if n > ruat::PROJECT_LIMIT + 128 * 1024 + 1 {
        return 0;
    }
    BYTES.with_borrow_mut(|b| {
        b.resize(n, 0);
        b.as_mut_ptr() as usize
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ruat_compute() -> usize {
    BYTES.with_borrow_mut(|b| {
        let result = std::str::from_utf8(b)
            .map_err(|e| e.to_string())
            .and_then(compute)
            .unwrap_or_else(|e| format!(r#"{{"error":{}}}"#, report::quote(&e)));
        *b = result.into_bytes();
        b.as_ptr() as usize
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ruat_size() -> usize {
    BYTES.with_borrow(|b| b.len())
}
