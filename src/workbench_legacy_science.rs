//! Typed read-only adapter for the legacy optical-fiber worksheet preview.
//! No native/UI parser, no inferred timestamps or units, and no raw edits.
#[path = "workbench_science_project.rs"]
mod science_project;
use super::{MAX_FILE, bits, open_local_csv, optional};
use crate::report::quote;
use ruat::{
    Result,
    data::{Cell, LegacyFiber, Origin, Projection, ProjectionOptions},
};
use std::{
    ffi::OsString,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};

const MAX_PREVIEW_TIMES: usize = 512;
const MAX_PREVIEW_CELLS: usize = 32_768;

fn number(arg: &OsString) -> Result<f64> {
    arg.to_str()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected a finite decimal for a legacy projection option".into())
}

fn options(mut tail: &[OsString]) -> Result<ProjectionOptions> {
    let mut opts = ProjectionOptions::default();
    while let Some((switch, rest)) = tail.split_first() {
        match (switch.to_str(), rest) {
            (Some("--gap"), [gap, later @ ..]) if opts.max_gap_s.is_none() => {
                opts.max_gap_s = Some(number(gap)?);
                tail = later;
            }
            (Some("--range"), [low, high, later @ ..]) if opts.accepted_range.is_none() => {
                opts.accepted_range = Some((number(low)?, number(high)?));
                tail = later;
            }
            _ => {
                return Err(
                    "expected optional --gap SECONDS and/or --range MIN MAX once each".into(),
                );
            }
        }
    }
    Ok(opts)
}

fn origin(cell: &Cell) -> (&'static str, Option<f64>, Option<f64>) {
    match cell.origin {
        Origin::Observed => ("observed", None, None),
        Origin::Suspect => ("suspect", None, None),
        Origin::Missing => ("missing", None, None),
        Origin::Unsampled => ("unsampled", None, None),
        Origin::Linear { left_s, right_s } => ("linear", Some(left_s), Some(right_s)),
    }
}

fn write_preview(
    fiber: &LegacyFiber,
    projected: &Projection,
    first: usize,
    last: usize,
    zone: &str,
    opts: ProjectionOptions,
    mut out: impl Write,
) -> std::io::Result<()> {
    write!(
        out,
        r#"{{"schema":1,"operation":"science-legacy","status":"computed","first_row":{first},"last_row":{last},"default_zone":{},"max_gap_s":"#,
        quote(zone)
    )?;
    optional(&mut out, opts.max_gap_s)?;
    out.write_all(br#","range":"#)?;
    if let Some((low, high)) = opts.accepted_range {
        out.write_all(b"[")?;
        bits(&mut out, low)?;
        out.write_all(b",")?;
        bits(&mut out, high)?;
        out.write_all(b"]")?;
    } else {
        out.write_all(b"null")?;
    }
    out.write_all(br#","observations":["#)?;
    for (i, (obs, source)) in fiber
        .observations()
        .iter()
        .zip(fiber.timestamp_sources())
        .enumerate()
    {
        if i != 0 {
            out.write_all(b",")?;
        }
        write!(
            out,
            r#"{{"label":{},"column":{},"date":{},"clock":{},"offset":{},"uses_default":{},"time":"#,
            quote(&obs.label),
            i + 2,
            quote(&source.date),
            quote(&source.clock),
            quote(&source.offset),
            source.used_default_offset,
        )?;
        bits(&mut out, obs.time_s)?;
        out.write_all(b"}")?;
    }
    out.write_all(br#"],"series":["#)?;
    for (i, sensor) in projected.series.iter().enumerate() {
        if i != 0 {
            out.write_all(b",")?;
        }
        let row = sensor
            .source_row
            .ok_or_else(|| std::io::Error::other("missing source sheet row"))?;
        write!(
            out,
            r#"{{"row":{row},"name":{},"unit":{},"distance":"#,
            quote(&sensor.name),
            quote(&sensor.unit)
        )?;
        bits(&mut out, sensor.distance_m)?;
        out.write_all(br#","cells":["#)?;
        for (j, cell) in sensor.cells.iter().enumerate() {
            if j != 0 {
                out.write_all(b",")?;
            }
            let (name, left, right) = origin(cell);
            write!(out, r#"["{name}","#)?;
            optional(&mut out, cell.original)?;
            out.write_all(b",")?;
            optional(&mut out, cell.value)?;
            out.write_all(b",")?;
            optional(&mut out, left)?;
            out.write_all(b",")?;
            optional(&mut out, right)?;
            out.write_all(b"]")?;
        }
        out.write_all(b"]}")?;
    }
    out.write_all(b"]}\n")?;
    out.flush()
}

pub(super) fn execute_project(action: &str, args: &[OsString]) -> Result<u8> {
    science_project::execute(action, args)
}

pub(super) fn execute(args: &[OsString]) -> Result<u8> {
    let [path, first, last, zone, unit, tail @ ..] = args else {
        return Err(
            "science-legacy CSV FIRST_ROW LAST_ROW OFFSET UNIT [--gap SECONDS] [--range MIN MAX]"
                .into(),
        );
    };
    let row = |value: &OsString| {
        value
            .to_str()
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or("invalid inclusive physical sheet row")
    };
    let (first, last) = (row(first)?, row(last)?);
    let zone = zone.to_str().ok_or("invalid source offset")?;
    let unit = unit.to_str().ok_or("invalid reading unit")?;
    let opts = options(tail)?;
    let (file, _) = open_local_csv(Path::new(path))?;
    let fiber = LegacyFiber::read(
        BufReader::new(file.take(MAX_FILE + 1)),
        first,
        last,
        (zone != "source").then_some(zone),
        unit,
    )
    .map_err(|err| err.to_string())?;
    let times = fiber.observations().len();
    if times > MAX_PREVIEW_TIMES || fiber.channels().len() * times > MAX_PREVIEW_CELLS {
        return Err(
            "native legacy preview allows at most 512 observations and 32768 selected cells".into(),
        );
    }
    // Exactly the source observation grid, not a fabricated resampling grid.
    let projection = fiber.project(None, opts).map_err(|err| err.to_string())?;
    if projection.times_s.len() != times
        || fiber.timestamp_sources().len() != times
        || projection.series.iter().any(|s| {
            s.source_row.is_none()
                || s.cells.len() != times
                || s.cells
                    .iter()
                    .any(|cell| !cell.has_source_row || cell.origin == Origin::Unsampled)
        })
    {
        return Err("legacy result does not match the source observation grid".into());
    }
    write_preview(
        &fiber,
        &projection,
        first,
        last,
        zone,
        opts,
        BufWriter::new(std::io::stdout().lock()),
    )
    .map_err(|err| err.to_string())?;
    Ok(0)
}
