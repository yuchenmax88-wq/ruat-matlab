mod analysis;
mod console;
mod mapped_cli;
mod mat4_cli;
mod mat5_cli;
mod model_exchange_cli;
mod physics_cli;
mod prj_cli;
mod workbench_cli;
use ruat::{
    Catalog, DATABASE_LIMIT, Database, Matrix, Model, PROJECT_LIMIT, Project, Result, Run,
    Workspace, report,
};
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
fn create(path: &Path, data: &str) -> Result<()> {
    fs::File::create_new(path)
        .and_then(|mut f| f.write_all(data.as_bytes()))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn database(args: &[std::ffi::OsString]) -> Result<u8> {
    let action = args.get(1).and_then(|a| a.to_str());
    let input = |i: usize| read(Path::new(&args[i]), DATABASE_LIMIT as u64);
    match (action, args.len()) {
        (Some("inspect"), 3 | 4) => {
            let key = args
                .get(3)
                .map(|s| s.to_str().ok_or("invalid record ID"))
                .transpose()?;
            println!("{}", Database::parse(&input(2)?)?.inspect(key)?);
        }
        (Some(op @ ("import" | "review")), 5) => {
            let db = Database::parse(&input(2)?)?;
            let batch = input(3)?;
            let (data, count) = if op == "import" {
                db.import(&batch)?
            } else {
                db.review(&batch)?
            };
            create(Path::new(&args[4]), &data)?;
            println!(r#"{{"schema":1,"status":"ok","changed":{count}}}"#);
        }
        _ => return Err("see --help for db inspect/import/review".into()),
    }
    Ok(0)
}

fn scan(project: &Project, args: &[std::ffi::OsString], single: bool) -> Result<u8> {
    let mut sources = Vec::new();
    if single {
        let [slot, unit, path] = args else {
            return Err("sweep FILE SLOT UNIT VECTOR.csv".into());
        };
        sources.push((
            slot.to_str().ok_or("invalid slot")?,
            unit.to_str().ok_or("invalid unit")?,
            Matrix::from_csv(&read(Path::new(path), 8192)?)?,
        ));
    } else {
        if !(1..=8).contains(&args.len()) {
            return Err("grid requires 1..8 axes".into());
        }
        for arg in args {
            let (parameter, source) = arg
                .to_str()
                .and_then(|s| s.split_once('='))
                .ok_or("expected SLOT:UNIT=FILE or SLOT:UNIT=@VARIABLE")?;
            let (slot, unit) = parameter.split_once(':').ok_or("expected SLOT:UNIT")?;
            let values = match source.strip_prefix('@') {
                Some(name) => project
                    .workspace()
                    .ok_or("no attached workspace")?
                    .get(name)?
                    .clone(),
                None => Matrix::from_csv(&read(Path::new(source), 8192)?)?,
            };
            sources.push((slot, unit, values));
        }
    }
    let axes: Vec<_> = sources
        .iter()
        .map(|(slot, unit, values)| ruat::Axis { slot, unit, values })
        .collect();
    let cases = project.grid(&axes)?;
    let describe = |a: &ruat::Axis| {
        format!(
            r#""slot":{},"unit":{}"#,
            report::quote(a.slot),
            report::quote(a.unit)
        )
    };
    let meta = if single {
        describe(&axes[0])
    } else {
        let columns = axes
            .iter()
            .map(|a| format!("{{{}}}", describe(a)))
            .collect::<Vec<_>>()
            .join(",");
        format!(r#""axes":[{columns}]"#)
    };
    let rows = cases
        .iter()
        .map(|case| {
            let points = case
                .outputs
                .iter()
                .map(|(name, symbol, y)| {
                    format!(
                        r#"{{"name":{},"unit":{},"value":{y}}}"#,
                        report::quote(name),
                        report::quote(symbol)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let values = case
                .inputs
                .iter()
                .map(f64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let inputs = if single {
                format!(r#""value":{values}"#)
            } else {
                format!(r#""inputs":[{values}]"#)
            };
            format!(r#"{{{inputs},"final":[{points}]}}"#)
        })
        .collect::<Vec<_>>()
        .join(",");
    println!(r#"{{"schema":1,"status":"unchecked",{meta},"cases":[{rows}]}}"#);
    Ok(0)
}

fn pack(args: &[std::ffi::OsString]) -> Result<u8> {
    if args.len() < 5 {
        return Err("expected pack DB MODEL NEW_PROJECT SLOT=ID@REV ...".into());
    }
    let db = Database::parse(&read(Path::new(&args[1]), DATABASE_LIMIT as u64)?)?;
    let mut model = read(Path::new(&args[2]), 128 * 1024)?;
    let mut workspace = None;
    let mut checks = None;
    let mut bindings = Vec::new();
    let mut options = args[4..].iter();
    while let Some(arg) = options.next() {
        match arg.to_str().ok_or("invalid binding")? {
            "--workspace" if workspace.is_none() => {
                workspace = Some(options.next().ok_or("missing workspace path")?)
            }
            "--checks" if checks.is_none() => {
                checks = Some(options.next().ok_or("missing checks path")?)
            }
            s if s.starts_with("--") => return Err(format!("unknown or repeated option {s}")),
            s => bindings.push(s),
        }
    }
    if let Some(path) = checks {
        let text = read(Path::new(path), 128 * 1024)?;
        let mut count = 0;
        model.push('\n');
        for line in text.trim_start_matches('\u{feff}').lines() {
            let statement = line.split('#').next().unwrap_or_default().trim();
            if statement.is_empty() {
                continue;
            }
            if statement.split_whitespace().next() != Some("check") {
                return Err("expected check statements only".into());
            }
            model.push_str(statement);
            model.push('\n');
            count += 1;
        }
        if count == 0 {
            return Err("empty checks file".into());
        }
    }
    let mut project = Project::pack(&db, &model, bindings)?;
    if let Some(path) = workspace {
        project = project.with_workspace(Workspace::parse(&read(
            Path::new(path),
            Workspace::FILE_LIMIT as u64,
        )?)?);
    }
    create(Path::new(&args[3]), &project.encode())?;
    println!(r#"{{"schema":1,"status":"packed"}}"#);
    Ok(0)
}

fn data_time(s: &str) -> Result<(f64, bool)> {
    if let Ok(x) = s.parse::<f64>() {
        if x.is_finite() {
            return Ok((x, false));
        }
        return Err("time must be finite".into());
    }
    ruat::data::parse_timestamp(s)
        .map(|x| (x, true))
        .map_err(|e| e.to_string())
}

fn fiber_times(times: &std::ffi::OsStr) -> Result<Vec<(f64, bool)>> {
    times
        .to_str()
        .ok_or("invalid time list")?
        .split(',')
        .take(ruat::data::MAX_BINS + 1)
        .map(data_time)
        .collect()
}
fn fiber_options(options: &[std::ffi::OsString]) -> Result<ruat::data::ProjectionOptions> {
    let value = |v: &std::ffi::OsStr| {
        v.to_str()
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or("invalid fiber numerical option")
    };
    let (max_gap_s, accepted_range) = match options {
        [] => (None, None),
        [gap] => (Some(value(gap)?), None),
        [gap, min, max] => (Some(value(gap)?), Some((value(min)?, value(max)?))),
        _ => return Err("fiber options require gap alone or gap + min + max".into()),
    };
    Ok(ruat::data::ProjectionOptions {
        max_gap_s,
        accepted_range,
    })
}
fn fiber_output(result: &ruat::data::Projection, html: bool) -> Result<u8> {
    let mut writer = std::io::BufWriter::new(std::io::stdout().lock());
    if html {
        result.write_html(&mut writer)
    } else {
        result.write_csv(&mut writer)
    }
    .map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    Ok(0)
}

fn execute() -> Result<u8> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--version" || args[0] == "-V") {
        println!("RUAT {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    if args.is_empty() || args[0] == "--help" {
        println!(
            "RUAT {}\nruat data CSV START END BINS\nruat data-mapped FILE DELIMITER HEADER TIME_COL VALUE_COL UNIT AXIS ZONE START END BINS\nruat scatter FILE DELIMITER HEADER X_COL Y_COL X_UNIT Y_UNIT\nruat histogram FILE DELIMITER HEADER COLUMN UNIT LOW HIGH BINS\nruat categories FILE DELIMITER HEADER COLUMN\nruat fiber|fiber-html CSV TIME[,TIME...] [MAX_GAP_S [MIN MAX]]\nruat legacy-fiber|legacy-fiber-html CSV FIRST_ROW LAST_ROW OFFSET UNIT [TIMES|-] [MAX_GAP_S [MIN MAX]]\nruat workbench help\nruat graph FILE [NEW_OUTPUT_DIR]\nruat physics FILE [NEW_OUTPUT_DIR]\nruat mat4 inspect FILE.mat\nruat mat4 import FILE.mat NEW.ruws [NAME ...]\nruat mat4 export FILE.ruws NEW.mat [NAME ...]\nruat mat5 inspect FILE.mat\nruat mat5 import FILE.mat NEW.ruws [NAME ...]\nruat mat5 export FILE.ruws NEW.mat [NAME ...]\nruat model-exchange inspect INPUT.mdl\nruat model-exchange import INPUT.mdl NEW.ruaw\nruat prj-inspect-definition PROJECT.xml  (monolithic MATLAB project metadata only; no launcher/linked descriptors)\nruat convert VALUE FROM TO\nruat sample WAVE.csv NAME linear|hold TIME_S\nruat verify ACTUAL.csv REFERENCE.csv ABS REL\nruat repl\nruat calc SCRIPT.m [NEW_OUTPUT_DIR [INPUT.csv]]\nruat resume WORKSPACE.ruws|PROJECT.ruat [SCRIPT [NEW_DIR]]\nruat run CATALOG.tsv PROJECT.ruat [NEW_OUTPUT_DIR] [--bind SCRIPT.m ID NAME]\nruat db inspect DB.tsv [ID@REV]\nruat db import DB.tsv BATCH.tsv NEW.tsv\nruat db review DB.tsv DECISIONS.tsv NEW.tsv\nruat pack DB.tsv MODEL.ruat NEW.ruat SLOT=ID@REV ... [--workspace FILE.ruws] [--checks CASE.checks]\nruat project FILE.ruat [NEW_OUTPUT_DIR]\nruat sweep FILE.ruat SLOT UNIT VECTOR.csv\nruat grid FILE.ruat SLOT:UNIT=VECTOR.csv|@VARIABLE ...\n0 verified or command completed, 1 mismatch, 2 invalid input or I/O, 3 unchecked simulation",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(0);
    }
    if args[0] == "categories" {
        return workbench_cli::execute_categories(&args[1..], false);
    }
    if args[0] == "histogram" {
        return workbench_cli::execute_histogram(&args[1..], false);
    }
    if args[0] == "scatter" {
        return workbench_cli::execute_scatter(&args[1..], false);
    }
    if args[0] == "data-mapped" {
        return mapped_cli::execute(&args[1..]);
    }
    if args[0] == "data" {
        let [_, path, start, end, bins] = args.as_slice() else {
            return Err("data CSV START_S END_S BINS".into());
        };
        let (start, start_is_date) = data_time(start.to_str().ok_or("invalid start")?)?;
        let (end, end_is_date) = data_time(end.to_str().ok_or("invalid end")?)?;
        let bins = bins
            .to_str()
            .and_then(|s| s.parse().ok())
            .ok_or("invalid bin count")?;
        let config = ruat::data::Window::new(start, end, bins).map_err(|e| e.to_string())?;
        let input =
            fs::File::open(path).map_err(|e| format!("{}: {e}", Path::new(path).display()))?;
        let output = ruat::data::analyze(std::io::BufReader::new(input), config)
            .map_err(|e| e.to_string())?;
        let mut writer = std::io::BufWriter::new(std::io::stdout().lock());
        if output.time_axis == ruat::data::TimeAxis::Seconds && (start_is_date || end_is_date) {
            return Err("calendar boundary requires a timestamp CSV axis".into());
        }
        output.write_json(&mut writer).map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
        return Ok(0);
    }
    if args[0] == "fiber" || args[0] == "fiber-html" {
        let [_, path, times, options @ ..] = args.as_slice() else {
            return Err("fiber|fiber-html CSV TIME[,TIME...] [MAX_GAP_S [MIN MAX]]".into());
        };
        let parsed = fiber_times(times)?;
        let times: Vec<_> = parsed.iter().map(|&(s, _)| s).collect();
        let config = fiber_options(options)?;
        let input =
            fs::File::open(path).map_err(|e| format!("{}: {e}", Path::new(path).display()))?;
        let result = ruat::data::project_fiber(std::io::BufReader::new(input), &times, config)
            .map_err(|e| e.to_string())?;
        if result.time_axis == ruat::data::TimeAxis::Seconds && parsed.iter().any(|(_, date)| *date)
        {
            return Err("calendar request requires a timestamp CSV axis".into());
        }
        return fiber_output(&result, args[0] == "fiber-html");
    }
    if args[0] == "legacy-fiber" || args[0] == "legacy-fiber-html" {
        let [_, path, first, last, offset, unit, tail @ ..] = args.as_slice() else {
            return Err("legacy-fiber|legacy-fiber-html CSV FIRST_ROW LAST_ROW OFFSET UNIT [TIMES|-] [MAX_GAP_S [MIN MAX]]".into());
        };
        let row = |v: &std::ffi::OsStr| {
            v.to_str()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or("invalid inclusive sheet row")
        };
        let zone = offset.to_str().ok_or("invalid source offset")?;
        let zone = (zone != "source").then_some(zone);
        let unit = unit.to_str().ok_or("invalid temperature unit")?;
        let (times, opts) = match tail.split_first() {
            None => (None, &[][..]),
            Some((times, opts)) if times == "-" => (None, opts),
            Some((times, opts)) => (
                Some(
                    fiber_times(times)?
                        .into_iter()
                        .map(|(t, _)| t)
                        .collect::<Vec<_>>(),
                ),
                opts,
            ),
        };
        let input =
            fs::File::open(path).map_err(|e| format!("{}: {e}", Path::new(path).display()))?;
        let table = ruat::data::LegacyFiber::read(
            std::io::BufReader::new(input),
            row(first)?,
            row(last)?,
            zone,
            unit,
        )
        .map_err(|e| e.to_string())?;
        let result = table
            .project(times.as_deref(), fiber_options(opts)?)
            .map_err(|e| e.to_string())?;
        return fiber_output(&result, args[0] == "legacy-fiber-html");
    }
    if args[0] == "workbench" {
        return workbench_cli::execute(&args);
    }
    if args[0] == "physics" {
        return physics_cli::execute(&args);
    }
    if args[0] == "mat4" {
        return mat4_cli::execute(&args[1..]);
    }
    if args[0] == "mat5" {
        return mat5_cli::execute(&args[1..]);
    }
    if args[0] == "model-exchange" {
        return model_exchange_cli::execute(&args[1..]);
    }
    if args[0] == "prj-inspect-definition" {
        return Ok(prj_cli::execute(&args[1..]));
    }
    if args[0] == "graph" {
        if !(2..=3).contains(&args.len()) {
            return Err("graph FILE [NEW_OUTPUT_DIR]".into());
        }
        let src = read(Path::new(&args[1]), ruat::graph::GRAPH_LIMIT as u64)?;
        let result = ruat::graph::Graph::parse(&src)?.run()?;
        let json = result.json();
        if let Some(out) = args.get(2) {
            let path = Path::new(out);
            fs::create_dir(path)
                .map_err(|e| format!("need a new directory at {}: {e}", path.display()))?;
            save(path, "waveforms.csv", &result.waves.csv())?;
            save(path, "result.json", &json)?;
        }
        println!("{json}");
        return Ok(3);
    }
    if args[0] == "verify" || args[0] == "sample" {
        return analysis::execute(&args);
    }
    if args[0] == "convert" {
        let [_, x, from, to] = args.as_slice() else {
            return Err("convert VALUE FROM TO".into());
        };
        let x = x
            .to_str()
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or("invalid value")?;
        let to = to.to_str().ok_or("invalid unit")?;
        let value = ruat::Unit::parse(from.to_str().ok_or("invalid unit")?)?
            .convert(x, ruat::Unit::parse(to)?)?;
        println!(
            r#"{{"schema":1,"status":"computed","value":{value},"unit":{}}}"#,
            report::quote(to)
        );
        return Ok(0);
    }
    if args[0] == "resume" {
        return console::resume(&args);
    }
    if args[0] == "db" {
        return database(&args);
    }
    if args[0] == "pack" {
        return pack(&args);
    }
    if args[0] == "project" || args[0] == "sweep" || args[0] == "grid" {
        let path = Path::new(args.get(1).ok_or("expected project file")?);
        let project = Project::parse(&read(path, PROJECT_LIMIT as u64)?)?;
        if args[0] == "project" {
            if args.len() > 3 {
                return Err("project FILE [NEW_OUTPUT_DIR]".into());
            }
            return output(project.run()?, path, args.get(2));
        }
        return scan(&project, &args[2..], args[0] == "sweep");
    }
    if args[0] == "calc" {
        return console::calc(&args);
    }
    if args[0] == "repl" && args.len() == 1 {
        return console::repl();
    }
    let (args, binding) = if let Some(i) = args.iter().position(|a| a == "--bind") {
        if args.len() != i + 4 {
            return Err("expected --bind SCRIPT.m ID NAME".into());
        }
        (&args[..i], Some(&args[i + 1..]))
    } else {
        (&args[..], None)
    };
    if !(3..=4).contains(&args.len()) || args[0] != "run" {
        return Err("usage: ruat run CATALOG.tsv PROJECT.ruat [NEW_OUTPUT_DIR]".into());
    }
    let mut db = Catalog::parse(&read(Path::new(&args[1]), 4 * 1024 * 1024)?)?;
    if let Some(b) = binding {
        let ws = console::script(Path::new(&b[0]), None)?;
        ws.bind(
            &mut db,
            b[1].to_str().ok_or("invalid ID")?,
            b[2].to_str().ok_or("invalid variable")?,
        )?;
    }
    let project = Path::new(&args[2]);
    let model = Model::parse(&db, &read(project, 128 * 1024)?)?;
    let run = model.run()?;
    if binding.is_some()
        && !run.bindings.iter().any(|b| {
            b.source.starts_with("workspace/")
                && Some(b.id.as_str()) == binding.and_then(|q| q[1].to_str())
        })
    {
        return Err("bound part not used by this model".into());
    }
    output(run, project, args.get(3))
}
fn output(run: Run, project: &Path, out: Option<&std::ffi::OsString>) -> Result<u8> {
    let json = report::json(&run);
    if let Some(out) = out {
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
