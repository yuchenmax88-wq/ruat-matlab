#![forbid(unsafe_code)]
use std::{
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let cmd = args.next();
    if cmd.as_ref().is_some_and(|x| x == "--help") && args.next().is_none() {
        println!("ruat-mlx-content preview INPUT.mlx");
        return Ok(());
    }
    let Some(path) = args.next() else {
        return Err("P_MLX_TEXT usage: ruat-mlx-content preview INPUT.mlx".into());
    };
    let path = Path::new(&path);
    if !cmd.as_ref().is_some_and(|x| x == "preview")
        || args.next().is_some()
        || !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("mlx"))
    {
        return Err("P_MLX_TEXT usage: ruat-mlx-content preview INPUT.mlx".into());
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| "P_MLX_TEXT input unavailable")?;
    if !meta.is_file() {
        return Err("P_MLX_TEXT expected regular file".into());
    }
    let mut f = std::fs::File::open(path).map_err(|_| "P_MLX_TEXT input unavailable")?;
    let meta = f
        .metadata()
        .map_err(|_| "P_MLX_TEXT input metadata unavailable")?;
    if !meta.is_file() {
        return Err("P_MLX_TEXT expected regular file".into());
    }
    let stamp = meta
        .modified()
        .map_err(|_| "P_MLX_TEXT input timestamp unavailable")?;
    let p = ruat_mlx_content::preview(&mut f, meta.len())?;
    let after = f
        .metadata()
        .map_err(|_| "P_MLX_TEXT input metadata unavailable")?;
    if after.len() != meta.len() || after.modified().ok() != Some(stamp) {
        return Err("P_MLX_TEXT input changed during read".into());
    }
    let mut out = io::stdout().lock();
    writeln!(out,r#"{{"schema":"ruat-mlx-text/1","status":"text-only","source_execution":false,"stored_results_decoded":false,"code_span":[{},{}],"ignored_members":[{}],"code":{}}}"#,
        p.code_span.start,p.code_span.end,p.ignored_members.iter().map(|s|quote(s)).collect::<Vec<_>>().join(","),quote(&p.code))
        .map_err(|_|"P_MLX_TEXT stdout write failed".into())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(s) => {
            eprintln!("{s}");
            ExitCode::from(2)
        }
    }
}
