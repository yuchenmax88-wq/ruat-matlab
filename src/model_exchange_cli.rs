//! Standalone new-only adapter for the inert classic MDL reader.
use crate::workbench_cli::save_new;
use ruat::{
    Result,
    exchange::mdl::{FILE_LIMIT, Mdl},
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::Read,
    path::Path,
};

const USAGE: &str = "P_MDL_USAGE expected model-exchange inspect INPUT.mdl or model-exchange import INPUT.mdl NEW.ruaw";

fn path<'a>(word: &'a OsString, suffix: &str) -> Result<&'a Path> {
    // .mdl is not detection: the codec independently rejects binary/XML.
    let p = Path::new(word);
    if p.extension().is_none_or(|v| v != suffix) {
        return Err(USAGE.into());
    }
    Ok(p)
}

fn read(input: &Path) -> Result<Vec<u8>> {
    let io = |why| format!("P_MDL_IO input: {why}");
    if !fs::metadata(input).map_err(io)?.is_file() {
        return Err("P_MDL_IO input is not a regular file".into());
    }
    let f = File::open(input).map_err(io)?;
    if !f.metadata().map_err(io)?.is_file() {
        return Err("P_MDL_IO input is not a regular file".into());
    }
    let mut bytes = Vec::new();
    f.take(FILE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() > FILE_LIMIT {
        return Err("P_MDL_LIMIT input exceeds 262144 bytes".into());
    }
    Ok(bytes)
}

const MLX_USAGE: &str = "P_MLX_USAGE expected model-exchange inspect-mlx INPUT.mlx";

fn inspect_mlx_cli(input: &OsString) -> Result<()> {
    let input = Path::new(input);
    if input.extension().is_none_or(|suffix| suffix != "mlx") {
        return Err(MLX_USAGE.into());
    }
    let io = |why| format!("P_MLX_IO input: {why}");
    if !fs::symlink_metadata(input).map_err(io)?.is_file() {
        return Err("P_MLX_IO expected an ordinary regular input file".into());
    }
    let mut reader = File::open(input).map_err(io)?;
    let before = reader.metadata().map_err(io)?;
    if !before.is_file() {
        return Err("P_MLX_IO opened input is not a regular file".into());
    }
    let meta = ruat::exchange::mlx_headers::inspect_mlx(&mut reader, before.len())
        .map_err(|e| e.to_string())?;
    let after = reader.metadata().map_err(io)?;
    if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
        return Err("P_MLX_IO input changed during inspection".into());
    }
    println!("{}", meta.report());
    Ok(())
}

pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let mode = args.first().and_then(|x| x.to_str());
    match (mode, args) {
        (Some("inspect-mlx"), [_, input]) => inspect_mlx_cli(input)?,
        (Some("inspect-mlx"), _) => return Err(MLX_USAGE.into()),
        (Some("inspect"), [_, input]) => {
            let decoded = Mdl::decode(&read(path(input, "mdl")?)?)?;
            println!("{}", decoded.inspection());
        }
        (Some("import"), [_, input, output]) => {
            let input = path(input, "mdl")?;
            let output = path(output, "ruaw")?;
            let (project, report) = Mdl::decode(&read(input)?)?.into_import()?;
            save_new(output, project.as_bytes()).map_err(|e| format!("P_MDL_DEST {e}"))?;
            println!("{report}");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(0)
}
