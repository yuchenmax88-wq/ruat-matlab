#![forbid(unsafe_code)]
#[allow(
    dead_code,
    reason = "Reuse the baseline no-replace writer without its read helper"
)]
#[path = "../../../src/engineering_project/storage.rs"]
mod storage;

use ruat::{Result, report::quote};
use std::{
    ffi::OsString,
    fs::File,
    io::{Cursor, Read},
    path::Path,
    process::ExitCode,
};
const USAGE: &str = "P_SLX_USAGE expected ruat-slx-r2024b import INPUT.slx NEW.ruaw";

fn acquire(src: &Path) -> Result<(Vec<u8>, u64)> {
    if !std::fs::symlink_metadata(src)
        .map_err(|_| "P_SLX_INPUT unreadable source")?
        .is_file()
    {
        return Err("P_SLX_INPUT expected a regular source".into());
    }
    let mut file = File::open(src).map_err(|_| "P_SLX_INPUT cannot open source")?;
    let first = file
        .metadata()
        .map_err(|_| "P_SLX_INPUT cannot inspect source")?;
    let modified = first
        .modified()
        .map_err(|_| "P_SLX_INPUT cannot establish source stamp")?;
    let cap = ruat::exchange::mlx_headers::FILE_LIMIT;
    if !first.is_file() || first.len() == 0 || first.len() > cap {
        return Err("P_SLX_INPUT source exceeds profile budget".into());
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "P_SLX_INPUT cannot read source")?;
    let after = file
        .metadata()
        .map_err(|_| "P_SLX_INPUT cannot recheck source")?;
    if after.len() != first.len()
        || bytes.len() as u64 != first.len()
        || after.modified().ok() != Some(modified)
    {
        return Err("P_SLX_INPUT source changed during acquisition".into());
    }
    Ok((bytes, first.len()))
}
fn execute(input: &[OsString]) -> Result<String> {
    if let [cmd, src] = input
        && cmd == "inspect"
    {
        let src = Path::new(src);
        if src.extension().is_none_or(|s| s != "slx") {
            return Err("P_SLX_USAGE expected ruat-slx-r2024b inspect INPUT.slx".into());
        }
        let (bytes, len) = acquire(src)?;
        return ruat_slx_r2024b::inspect(&mut Cursor::new(bytes), len).map(inspect_output);
    }

    let [cmd, src, dst] = input else {
        return Err(USAGE.into());
    };
    let src = Path::new(src);
    let dst = Path::new(dst);
    if cmd != "import"
        || src.extension().is_none_or(|s| s != "slx")
        || dst.extension().is_none_or(|s| s != "ruaw")
    {
        return Err(USAGE.into());
    }
    let (bytes, len) = acquire(src)?;
    let model = ruat_slx_r2024b::import(&mut Cursor::new(bytes), len)?;
    storage::save_new(dst, model.as_bytes()).map_err(|e| format!("P_SLX_DEST {e}"))?;
    let ignored = ruat_slx_r2024b::IGNORED
        .iter()
        .map(|s| quote(s))
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!(
        concat!(
            r#"{{"schema":"ruat-slx-r2024b/1","status":"saved","profile":"three-block-scalar-out1","#,
            r#""source":{{"sample_time_s":1,"stop_time_s":3,"solver":"FixedStepDiscrete","observation":"Out1","output_port":1}},"#,
            r#""native":{{"model":"ruat-graph 1","canvas":"stored","outport_projection":"terminal-log","source_execution":false}},"#,
            r#""unread_auxiliary_parts":[{}],"modeling_scope":"stateless fixed-step aligned samples"}}"#
        ),
        ignored
    ))
}

fn main() -> ExitCode {
    match execute(&std::env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            println!(
                r#"{{"schema":"ruat-slx-r2024b/1","status":"error","message":{}}}"#,
                quote(&message)
            );
            ExitCode::from(2)
        }
    }
}

fn inspect_output(p: ruat_slx_r2024b::Inspection) -> String {
    let nodes = p
        .nodes
        .iter()
        .map(|n| {
            format!(
                r#"{{"sid":{},"name":{},"kind":{},"kind_supported":{}}}"#,
                n.sid,
                quote(&n.name),
                quote(&n.kind),
                n.kind_supported
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let wires = p
        .wires
        .iter()
        .map(|w| {
            format!(
                r#"{{"src":{{"sid":{},"port":{}}},"dst":{{"sid":{},"port":{}}}}}"#,
                w.src.sid, w.src.port, w.dst.sid, w.dst.port
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"schema":"ruat-slx-r2024b/1","status":"inspect_only","runnable":false,"source_execution":false,"unknown_ports":"syntax_only","nodes":[{}],"wires":[{}]}}"#,
        nodes, wires
    )
}
