//! Standalone file adapter for the pure MAT4 codec.
use crate::workbench_cli::save_new;
use ruat::{
    Result, Workspace,
    exchange::mat4::{self, Mat4, Selection},
    report::quote,
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const USAGE: &str = "P_MAT4_USAGE expected mat4 inspect FILE.mat, import FILE.mat NEW.ruws [NAME ...], or export FILE.ruws NEW.mat [NAME ...]";

fn path(word: &OsString, suffix: &str) -> Result<PathBuf> {
    let p = Path::new(word);
    if p.extension().is_none_or(|got| got != suffix) {
        return Err(USAGE.into());
    }
    Ok(p.to_owned())
}

fn read(path: &Path, limit: usize, description: &str) -> Result<Vec<u8>> {
    let io = |e| format!("P_MAT4_IO {description}: {e}");
    if !fs::metadata(path).map_err(io)?.is_file() {
        return Err(format!("P_MAT4_IO {description}: expected a regular file"));
    }
    let file = File::open(path).map_err(io)?;
    if !file.metadata().map_err(io)?.is_file() {
        return Err(format!("P_MAT4_IO {description}: expected a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() > limit {
        return Err(format!("P_MAT4_LIMIT {description} exceeds byte limit"));
    }
    Ok(bytes)
}

fn workspace_error(message: String) -> String {
    let capacity = message == "workspace history limit"
        || message
            .strip_prefix("workspace row ")
            .and_then(|m| m.split_once(": "))
            .is_some_and(|(_, detail)| detail == "workspace limit");
    let code = if capacity { "LIMIT" } else { "WORKSPACE" };
    format!("P_MAT4_{code} {message}")
}

fn names(args: &[OsString]) -> Result<Vec<&str>> {
    if args.len() > 128 {
        return Err("P_MAT4_SELECTION expected at most 128 selectors".into());
    }
    args.iter()
        .map(|word| {
            word.to_str()
                .ok_or_else(|| "P_MAT4_SELECTION selector is not UTF-8".into())
        })
        .collect()
}

fn strings(values: &[String]) -> String {
    let values = values
        .iter()
        .map(|s| quote(s))
        .collect::<Vec<_>>()
        .join(",");
    format!("[{values}]")
}

fn selection(x: &Selection) -> String {
    format!(
        r#""selected":{},"excluded":{}"#,
        strings(&x.selected),
        strings(&x.excluded)
    )
}

fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    save_new(path, bytes).map_err(|e| format!("P_MAT4_DEST {e}"))
}

pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let mode = args.first().and_then(|a| a.to_str());
    match (mode, args) {
        (Some("inspect"), [_, input]) => {
            let input = path(input, "mat")?;
            let mat = Mat4::decode(&read(&input, mat4::FILE_LIMIT, "MAT input")?)?;
            let variables = mat
                .variables
                .iter()
                .map(|var| {
                    format!(
                        r#"{{"name":{},"rows":{},"cols":{},"kind":"{}","byte_offset":{}}}"#,
                        quote(&var.name),
                        var.rows,
                        var.cols,
                        var.kind(),
                        var.byte_offset,
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            println!(
                concat!(
                    r#"{{"schema":"ruat-mat4/1","operation":"inspect","status":"ok","#,
                    r#""wire_format":"mat4","encoding":"finite-f64-dense-2d","source_endian":"{}","#,
                    r#""bytes":{},"components":{},"variables":[{}]}}"#
                ),
                mat.source_endian.label(),
                mat.bytes,
                mat.components,
                variables,
            );
        }
        (Some("import"), [_, input, output, requested @ ..]) => {
            let input = path(input, "mat")?;
            let output = path(output, "ruws")?;
            let mat = Mat4::decode(&read(&input, mat4::FILE_LIMIT, "MAT input")?)?;
            let imported = mat.import(&names(requested)?)?;
            let encoded = imported.workspace.encode();
            if encoded.len() > Workspace::FILE_LIMIT {
                return Err("P_MAT4_LIMIT encoded workspace exceeds byte limit".into());
            }
            let format = encoded
                .lines()
                .next()
                .ok_or("P_MAT4_WORKSPACE missing workspace header")?;
            publish(&output, encoded.as_bytes())?;
            println!(
                r#"{{"schema":"ruat-mat4/1","operation":"import","status":"ok","source_endian":"{}","workspace_format":{},{}}}"#,
                mat.source_endian.label(),
                quote(format),
                selection(&imported.selection),
            );
        }
        (Some("export"), [_, input, output, requested @ ..]) => {
            let input = path(input, "ruws")?;
            let output = path(output, "mat")?;
            let data = read(&input, Workspace::FILE_LIMIT, "workspace input")?;
            let text = std::str::from_utf8(&data)
                .map_err(|_| "P_MAT4_WORKSPACE expected UTF-8 workspace")?;
            let workspace = Workspace::parse(text).map_err(workspace_error)?;
            let encoded = mat4::encode(&workspace, &names(requested)?)?;
            publish(&output, &encoded.bytes)?;
            println!(
                concat!(
                    r#"{{"schema":"ruat-mat4/1","operation":"export","status":"ok","target_endian":"little","#,
                    r#""bytes":{},"history_entries_omitted":{},{}}}"#
                ),
                encoded.bytes.len(),
                encoded.history_entries_omitted,
                selection(&encoded.selection),
            );
        }
        _ => return Err(USAGE.into()),
    }
    Ok(0)
}
