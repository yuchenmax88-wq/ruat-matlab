//! Standalone, inert Level 5 workspace exchange adapter.
use crate::workbench_cli::save_new;
use ruat::{
    Result, Workspace,
    exchange::mat5::{self, Mat5, Selection},
    report::quote,
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::Read,
    path::Path,
};

const USAGE: &str = "P_MAT5_USAGE expected mat5 inspect FILE.mat, import FILE.mat NEW.ruws [NAME ...], or export FILE.ruws NEW.mat [NAME ...]";

fn path<'a>(word: &'a OsString, suffix: &str) -> Result<&'a Path> {
    let p = Path::new(word);
    if p.extension().is_none_or(|got| got != suffix) {
        return Err(USAGE.into());
    }
    Ok(p)
}

fn read(path: &Path, limit: usize, label: &str) -> Result<Vec<u8>> {
    let io = |e| format!("P_MAT5_IO {label}: {e}");
    if !fs::metadata(path).map_err(io)?.is_file() {
        return Err(format!("P_MAT5_IO {label}: expected a regular file"));
    }
    let file = File::open(path).map_err(io)?;
    if !file.metadata().map_err(io)?.is_file() {
        return Err(format!("P_MAT5_IO {label}: expected a regular file"));
    }
    let mut data = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(io)?;
    if data.len() > limit {
        return Err(format!("P_MAT5_LIMIT {label} exceeds byte limit"));
    }
    Ok(data)
}

fn names(args: &[OsString]) -> Result<Vec<&str>> {
    if args.len() > 128 {
        return Err("P_MAT5_SELECTION expected at most 128 selectors".into());
    }
    args.iter()
        .map(|s| {
            s.to_str()
                .ok_or_else(|| "P_MAT5_SELECTION selector is not UTF-8".into())
        })
        .collect()
}

fn workspace_error(message: String) -> String {
    let capacity = message == "workspace history limit"
        || message
            .strip_prefix("workspace row ")
            .and_then(|m| m.split_once(": "))
            .is_some_and(|(_, detail)| detail == "workspace limit");
    format!(
        "P_MAT5_{} {message}",
        if capacity { "LIMIT" } else { "WORKSPACE" }
    )
}

fn selection(value: &Selection) -> String {
    let array = |names: &[String]| names.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
    format!(
        r#""selected":[{}],"excluded":[{}]"#,
        array(&value.selected),
        array(&value.excluded)
    )
}

fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    save_new(path, bytes).map_err(|e| format!("P_MAT5_DEST {e}"))
}

pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let action = args.first().and_then(|a| a.to_str());
    match (action, args) {
        (Some("inspect"), [_, input]) => {
            let input = path(input, "mat")?;
            let mat = Mat5::decode(&read(input, mat5::FILE_LIMIT, "MAT input")?)?;
            let vars = mat
                .variables
                .iter()
                .map(|var| {
                    format!(
                        r#"{{"name":{},"rows":{},"cols":{},"kind":"real","byte_offset":{}}}"#,
                        quote(&var.name),
                        var.rows,
                        var.cols,
                        var.byte_offset
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            println!(
                concat!(
                    r#"{{"schema":"ruat-mat5/1","operation":"inspect","status":"ok","#,
                    r#""wire_format":"mat5","encoding":"finite-real-f64-dense-2d","header_version":{},"#,
                    r#""source_endian":"{}","bytes":{},"components":{},"variables":[{}]}}"#
                ),
                mat5::VERSION,
                mat.source_endian.label(),
                mat.bytes,
                mat.components,
                vars
            );
        }
        (Some("import"), [_, input, output, requested @ ..]) => {
            let input = path(input, "mat")?;
            let output = path(output, "ruws")?;
            let mat = Mat5::decode(&read(input, mat5::FILE_LIMIT, "MAT input")?)?;
            let picked = mat.import(&names(requested)?)?;
            let encoded = picked.workspace.encode();
            if encoded.len() > Workspace::FILE_LIMIT {
                return Err("P_MAT5_LIMIT encoded workspace exceeds byte limit".into());
            }
            let format = encoded
                .lines()
                .next()
                .ok_or("P_MAT5_WORKSPACE missing workspace header")?;
            publish(output, encoded.as_bytes())?;
            println!(
                r#"{{"schema":"ruat-mat5/1","operation":"import","status":"ok","source_endian":"{}","workspace_format":{},{}}}"#,
                mat.source_endian.label(),
                quote(format),
                selection(&picked.selection)
            );
        }
        (Some("export"), [_, input, output, requested @ ..]) => {
            let input = path(input, "ruws")?;
            let output = path(output, "mat")?;
            let bytes = read(input, Workspace::FILE_LIMIT, "workspace input")?;
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| "P_MAT5_WORKSPACE expected UTF-8 workspace")?;
            let state = Workspace::parse(text).map_err(workspace_error)?;
            let output_mat = mat5::encode(&state, &names(requested)?)?;
            publish(output, &output_mat.bytes)?;
            println!(
                concat!(
                    r#"{{"schema":"ruat-mat5/1","operation":"export","status":"ok","target_endian":"little","#,
                    r#""bytes":{},"history_entries_omitted":{},{}}}"#
                ),
                output_mat.bytes.len(),
                output_mat.history_entries_omitted,
                selection(&output_mat.selection)
            );
        }
        _ => return Err(USAGE.into()),
    }
    Ok(0)
}
