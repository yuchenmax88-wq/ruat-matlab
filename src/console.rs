use super::{read, save};
use ruat::{Matrix, Result, Workspace};
use std::{
    ffi::OsString,
    fs,
    io::{self, BufRead, Write},
    path::Path,
};

pub fn script(path: &Path, data: Option<&OsString>) -> Result<Workspace> {
    let mut w = Workspace::default();
    if let Some(csv) = data {
        w.insert(
            "data",
            Matrix::from_csv(&read(Path::new(csv), 4 * 1024 * 1024)?)?,
        )?;
    }
    evaluate_script(w, &read(path, 128 * 1024)?)
}

pub(crate) fn evaluate_script(mut workspace: Workspace, source: &str) -> Result<Workspace> {
    workspace.eval(source)?;
    Ok(workspace)
}
pub fn calc(args: &[OsString]) -> Result<u8> {
    if !(2..=4).contains(&args.len()) {
        return Err("calc SCRIPT.m [NEW_DIRECTORY [INPUT.csv]]".into());
    }
    let w = script(Path::new(&args[1]), args.get(3))?;
    export(&w, args.get(2))
}

pub fn resume(args: &[OsString]) -> Result<u8> {
    if !(2..=4).contains(&args.len()) {
        return Err("resume FILE [SCRIPT [NEW_DIRECTORY]]".into());
    }
    let text = read(Path::new(&args[1]), ruat::PROJECT_LIMIT as u64)?;
    let mut ws = if text.trim_start_matches('\u{feff}').lines().next() == Some("ruat 2") {
        ruat::Project::parse(&text)?
            .into_workspace()
            .ok_or("no saved workspace in project")?
    } else {
        Workspace::parse(&text)?
    };
    if let Some(script) = args.get(2) {
        ws.eval(&read(Path::new(script), 128 * 1024)?)?;
    }
    export(&ws, args.get(3))
}

fn export(w: &Workspace, output: Option<&OsString>) -> Result<u8> {
    let json = w.json();
    if let Some(out) = output {
        let dir = Path::new(out);
        fs::create_dir(dir).map_err(|e| format!("new output directory: {e}"))?;
        for (i, (name, m)) in w.variables().iter().enumerate() {
            // Prefix distinguishes case-only names and avoids Windows device names.
            save(dir, &format!("{i:03}_{name}.csv"), &m.real().csv())?;
            if let Some(im) = m.imaginary() {
                save(dir, &format!("{i:03}_{name}_imag.csv"), &im.csv())?;
            }
        }
        save(dir, "workspace.json", &json)?;
        save(dir, "workspace.ruws", &w.encode())?;
    }
    println!("{json}");
    Ok(0)
}
pub fn repl() -> Result<u8> {
    let mut w = Workspace::default();
    let mut lines = io::stdin().lock().lines();
    println!("RUAT    :vars    :history    :clear    :quit");
    loop {
        print!(">> ");
        io::stdout().flush().map_err(|e| e.to_string())?;
        let Some(line) = lines.next() else { break };
        let line = line.map_err(|e| e.to_string())?;
        match line.trim() {
            "" => continue,
            ":quit" => break,
            ":clear" => w = Workspace::default(),
            ":vars" => {
                for (name, m) in w.variables() {
                    println!("{name}  {:?}", m.dims())
                }
            }
            ":history" => {
                for row in w.history() {
                    println!("{row}")
                }
            }
            cmd => match w.eval(cmd) {
                Ok(values) => {
                    for s in values {
                        println!("{s}")
                    }
                }
                Err(e) => eprintln!("{e}"),
            },
        }
    }
    Ok(0)
}
