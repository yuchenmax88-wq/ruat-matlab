//! Explicit read-only original-sample experiment for CSV, mapped text and
//! bounded workbook projections. This command never opens a file or workbook.
use crate::report::quote;
use ruat::{
    Result,
    data::{
        ColumnMapping, MappedFormat,
        processing::{FitSlope, Reading},
        processing_source::{self, ExcelSystem, Origin, OriginalSeries, WorkbookSelection},
    },
};
use std::{
    ffi::OsString,
    fmt::Write as _,
    io::{self, Read, Write as _},
};

const INPUT_MAX: usize = 16 * 1024 * 1024;
const REPLY_MAX: usize = 4 * 1024 * 1024;

fn num(raw: &str) -> Result<usize> {
    raw.parse::<usize>()
        .ok()
        .filter(|&v| v > 0 && v.to_string() == raw)
        .ok_or_else(|| "P_SERIES_REQUEST expected positive physical index".into())
}
fn seconds(raw: &str) -> Result<f64> {
    raw.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .filter(|&n| {
            n != 0.
                || !raw
                    .split(['e', 'E'])
                    .next()
                    .is_some_and(|r| r.bytes().any(|b| (b'1'..=b'9').contains(&b)))
        })
        .ok_or_else(|| "P_SERIES_REQUEST expected finite seconds without nonzero underflow".into())
}
fn bits(v: f64) -> String {
    format!("\"{:016x}\"", v.to_bits())
}
fn maybe(v: Option<f64>) -> String {
    v.map_or_else(|| "null".into(), bits)
}
enum Request {
    Samples,
    Fit(f64, f64, Option<f64>),
    Smooth(f64, f64, Option<f64>, usize),
}
fn mode<'a>(args: &'a [&str]) -> Result<(Request, &'a [&'a str])> {
    match args {
        ["samples",tail @ ..]=>Ok((Request::Samples,tail)),
        ["fit",a,b,g,tail @ ..]=>Ok((Request::Fit(seconds(a)?,seconds(b)?,gap(g)?),tail)),
        ["smooth",a,b,g,w,tail @ ..]=>Ok((Request::Smooth(seconds(a)?,seconds(b)?,gap(g)?,num(w)?),tail)),
        _=>Err("P_SERIES_REQUEST expected samples|fit START END GAP|smooth START END GAP WIDTH before source options".into())
    }
}
fn gap(s: &str) -> Result<Option<f64>> {
    if s == "none" {
        Ok(None)
    } else {
        seconds(s).map(Some)
    }
}

fn series(source: &[&str], raw: &[u8]) -> Result<OriginalSeries> {
    let data = match source {
        ["csv", col] => processing_source::canonical(raw, num(col)?),
        ["mapped", delim, head, time, y, unit, axis, zone, witness] => {
            let layout = MappedFormat::parse(delim, head).map_err(|e| e.to_string())?;
            let m = ColumnMapping::new(
                layout,
                num(time)?,
                num(y)?,
                unit,
                axis,
                zone,
                (*witness != "-").then_some(*witness),
            )
            .map_err(|e| e.to_string())?;
            processing_source::mapped_text(raw, &m)
        }
        [
            "xlsx-projection",
            digest,
            sheet,
            r1,
            r2,
            c1,
            c2,
            t,
            y,
            unit,
            system,
            zone,
        ] => {
            let date_system = match *system {
                "1900" => ExcelSystem::Y1900,
                "1904" => ExcelSystem::Y1904,
                _ => return Err("P_SERIES_REQUEST expected actual workbook date system".into()),
            };
            processing_source::frozen_workbook(
                raw,
                WorkbookSelection {
                    sha256: (*digest).into(),
                    sheet: (*sheet).into(),
                    row_first: num(r1)? as u64,
                    row_last: num(r2)? as u64,
                    col_first: num(c1)?,
                    col_last: num(c2)?,
                    time_column: num(t)?,
                    measurement_column: num(y)?,
                    unit: (*unit).into(),
                    date_system,
                    serial_fixed_offset: (*zone != "none").then(|| (*zone).to_owned()),
                },
            )
        }
        _ => return Err("P_SERIES_REQUEST unsupported source or missing selected columns".into()),
    };
    data.map_err(|e| e.to_string())
}

fn response(src: OriginalSeries, req: Request) -> Result<String> {
    let zone = src
        .default_offset
        .as_deref()
        .map_or_else(|| "null".into(), quote);
    let origin = match &src.origin {
        Origin::CanonicalCsv { measurement } => format!(
            "{{\"kind\":\"canonical_csv\",\"measurement\":{}}}",
            quote(measurement)
        ),
        Origin::MappedText {
            time_label,
            measurement_label,
            layout_witness,
        } => format!(
            "{{\"kind\":\"mapped_text\",\"time_label\":{},\"measurement_label\":{},\"layout_witness\":{}}}",
            quote(time_label),
            quote(measurement_label),
            quote(layout_witness)
        ),
        Origin::Workbook(w) => format!(
            "{{\"kind\":\"workbook_projection\",\"source_sha256\":{},\"sheet\":{},\"range\":{},\"date_system\":\"{}\",\"precision\":{}}}",
            quote(&w.sha256),
            quote(&w.sheet),
            quote(&w.range()),
            if w.date_system == ExcelSystem::Y1904 {
                "1904"
            } else {
                "1900"
            },
            if w.serial_fixed_offset.is_some() {
                "\"civil microseconds nearest-even in managed adapter, then binary64 UTC; original decimal retained\""
            } else {
                "null"
            }
        ),
    };
    let mut out = format!(
        "{{\"schema\":1,\"operation\":\"science-series-process\",\"status\":\"computed\",\"time_axis\":{},\"unit\":{},\"default_offset\":{zone},\"origin\":{origin},\"samples\":[",
        quote(src.time_axis.as_str()),
        quote(&src.unit)
    );
    for (i, p) in src.samples().iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        let value = match p.measurement.reading {
            Reading::Observed(v) => Some(v),
            Reading::Missing => None,
            _ => return Err("P_SERIES_ORIGINAL invalid observed state".into()),
        };
        let token = p
            .original_measurement
            .as_deref()
            .map_or_else(|| "null".into(), quote);
        write!(
            out,
            "[{},{},{},{},{},{},{},{token}]",
            p.measurement.source.row,
            p.time_cell.column,
            p.measurement.source.column,
            bits(p.measurement.time_s),
            maybe(value),
            quote(p.authored_axis.label()),
            quote(&p.original_time)
        )
        .map_err(|e| e.to_string())?;
    }
    out.push(']');
    match req {
        Request::Samples => {}
        Request::Fit(a, b, g) => {
            let fit = src.fit(a, b, g).map_err(|e| e.to_string())?;
            let (kind, slope) = match fit.slope {
                FitSlope::Resolved(v) => ("resolved", Some(v)),
                FitSlope::ConstantRecord => ("constant_record", Some(0.)),
                FitSlope::BelowRoundoff => ("below_roundoff", None),
            };
            write!(out,",\"fit\":{{\"observed\":{},\"missing\":{},\"segments\":{},\"kind\":\"{kind}\",\"slope\":{},\"rmse\":{},\"r_squared\":{}}}",
                fit.scope.counts.observed,fit.scope.counts.missing,fit.scope.counts.segments,maybe(slope),maybe(fit.rmse),maybe(fit.r_squared)).map_err(|e| e.to_string())?;
        }
        Request::Smooth(a, b, g, w) => {
            let smooth = src.smooth(a, b, g, w).map_err(|e| e.to_string())?;
            write!(out,",\"smooth\":{{\"width\":{},\"observed\":{},\"missing\":{},\"segments\":{},\"centers\":[",w,
                smooth.scope.counts.observed,smooth.scope.counts.missing,smooth.scope.counts.segments).map_err(|e|e.to_string())?;
            for (i, v) in smooth.points.iter().enumerate() {
                if i != 0 {
                    out.push(',');
                }
                write!(
                    out,
                    "[{},{},{},{},{},{}]",
                    v.center.source.row,
                    v.center.source.column,
                    bits(v.center.time_s),
                    v.first.source.row,
                    v.last.source.row,
                    bits(v.mean)
                )
                .map_err(|e| e.to_string())?;
            }
            out.push_str("]}");
        }
    }
    out.push_str("}\n");
    if out.len() > REPLY_MAX {
        return Err("P_SERIES_LIMIT reply exceeds dedicated four MiB cap".into());
    }
    Ok(out)
}

pub(super) fn execute(args: &[OsString]) -> Result<u8> {
    let options = args
        .iter()
        .map(|s| {
            s.to_str()
                .filter(|v| v.len() <= MAX_ARG_BYTES && !v.chars().any(char::is_control))
                .ok_or("P_SERIES_REQUEST bounded UTF-8 options required")
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let (req, source) = mode(&options)?;
    let mut raw = Vec::new();
    io::stdin()
        .lock()
        .take(INPUT_MAX as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() > INPUT_MAX {
        return Err("P_SERIES_LIMIT input exceeds 16 MiB".into());
    }
    let result = response(series(source, &raw)?, req)?;
    io::stdout()
        .lock()
        .write_all(result.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(0)
}
const MAX_ARG_BYTES: usize = 64 * (96 * 2 + 1);
