use ruat::{Catalog, Model, Result, report};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    process::ExitCode,
};

fn read(path: &Path, limit: u64) -> Result<String> {
    let mut text = String::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_string(&mut text))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if text.len() as u64 > limit {
        return Err(format!("{}: input too large", path.display()));
    }
    Ok(text)
}
fn save(dir: &Path, name: &str, s: &str) -> Result<()> {
    fs::File::create_new(dir.join(name))
        .and_then(|mut f| f.write_all(s.as_bytes()))
        .map_err(|e| format!("{name}: {e}"))
}
fn execute() -> Result<u8> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() || args[0] == "--help" {
        println!(
            "RUAT {}\nruat run CATALOG.tsv PROJECT.ruat [NEW_OUTPUT_DIR]\n0 verified, 1 mismatch, 2 invalid input or I/O, 3 unchecked",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(0);
    }
    if !(3..=4).contains(&args.len()) || args[0] != "run" {
        return Err("usage: ruat run CATALOG.tsv PROJECT.ruat [NEW_OUTPUT_DIR]".into());
    }
    let db = Catalog::parse(&read(Path::new(&args[1]), 4 * 1024 * 1024)?)?;
    let project = Path::new(&args[2]);
    let model = Model::parse(&db, &read(project, 128 * 1024)?)?;
    let run = model.run()?;
    let json = report::json(&run);
    if let Some(out) = args.get(3) {
        let dir = Path::new(out);
        fs::create_dir(dir)
            .map_err(|e| format!("need a new directory at {}: {e}", dir.display()))?;
        let name = project.file_name().unwrap_or_default().to_string_lossy();
        save(dir, "waveforms.csv", &report::csv(&run))?;
        save(dir, "report.html", &report::html(&run, &name))?;
        save(dir, "result.json", &json)?;
    }
    println!("{json}");
    Ok(match run.status() {
        "pass" => 0,
        "fail" => 1,
        _ => 3,
    })
}
fn main() -> ExitCode {
    match execute() {
        Ok(code) => code.into(),
        Err(message) => {
            println!(
                r#"{{"schema":1,"status":"error","message":{}}}"#,
                report::quote(&message)
            );
            2.into()
        }
    }
}
