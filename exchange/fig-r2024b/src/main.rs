#![forbid(unsafe_code)]
use ruat_fig_r2024b::{MAX_INPUT_BYTES, project_xy};
use std::{
    fmt::Write as _,
    io::{self, Read, Write as _},
    process::ExitCode,
};
fn render() -> Result<String, &'static str> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("project-xy"))
        || args.next().as_deref() != Some(std::ffi::OsStr::new("--stdin"))
        || args.next().is_some()
    {
        return Err("usage: ruat-fig-r2024b project-xy --stdin < FILE.fig");
    }
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take((MAX_INPUT_BYTES + 1) as u64)
        .read_to_end(&mut input)
        .map_err(|_| "input-io")?;
    if input.len() > MAX_INPUT_BYTES {
        return Err("input-size");
    }
    let v = project_xy(&input).map_err(|e| e.0)?;
    let [x, y] = v.source_spans();
    let mut out = format!(
        "{{\"schema\":\"ruat.fig.xy.bits/1\",\"x_bytes\":[{},{}],\"y_bytes\":[{},{}],\"pairs\":[",
        x.start, x.end, y.start, y.end
    );
    for (i, (xb, yb)) in v.pairs().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, "[\"{xb:016x}\",\"{yb:016x}\"]").map_err(|_| "format")?;
    }
    out.push_str("]}\n");
    Ok(out)
}
fn main() -> ExitCode {
    match render() {
        Ok(s) => {
            if io::stdout().lock().write_all(s.as_bytes()).is_ok() {
                ExitCode::SUCCESS
            } else {
                eprintln!("P_FIG: output-io");
                ExitCode::from(2)
            }
        }
        Err(code) => {
            eprintln!("P_FIG: {code}");
            ExitCode::from(2)
        }
    }
}
