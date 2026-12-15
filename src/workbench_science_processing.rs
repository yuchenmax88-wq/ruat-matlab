//! Read-only original-sample processing for one row of a frozen .rusp.
//! Native use only: no paths, exporting, dearchiving or mutating a capture.
//! The nonce correlates a single pipe request. It is not a content signature.
use crate::report::quote;
use ruat::{
    Result,
    data::{
        MAX_SCIENCE_CAPTURE_TIMES,
        processing::{
            FULL_WINDOW_MEAN_METHOD, FitSlope, LINE_FIT_METHOD, MAX_SMOOTH_WINDOW, MeanPrecision,
            ProcessingScope, Reading, SampleKey,
        },
        processing_capture::{AnalysisWindow, CaptureExclusion, CaptureProcessingSeries},
    },
    engineering_project::ScienceProject,
};
use std::{
    ffi::{OsStr, OsString},
    fmt::Write as _,
    io::{Read, Write as _},
};

const NATIVE_ARCHIVE_BYTES: usize = 16 * 1024 * 1024;
const WIRE_BYTES: usize = 512 * 1024;

// Struct and output deliberately stay local to the command adapter.
#[derive(Clone, Copy)]
enum Method {
    Fit,
    Smooth(usize),
}
struct Request<'a> {
    nonce: &'a str,
    row: usize,
    span: AnalysisWindow,
    method: Method,
}

fn text(arg: &OsStr) -> Result<&str> {
    arg.to_str()
        .filter(|s| s.len() <= 64)
        .ok_or_else(|| "P_PROCESS_REQUEST expected a short UTF-8 option".into())
}

fn natural(arg: &OsStr) -> Result<usize> {
    let s = text(arg)?;
    s.parse::<usize>()
        .ok()
        .filter(|v| *v > 0 && v.to_string() == s)
        .ok_or_else(|| "P_PROCESS_REQUEST expected canonical positive decimal".into())
}

fn decimal(arg: &OsStr) -> Result<f64> {
    let s = text(arg)?;
    let value = s
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or("P_PROCESS_REQUEST expected finite seconds")?;
    if value == 0.
        && s.split(['e', 'E'])
            .next()
            .is_some_and(|m| m.bytes().any(|b| matches!(b, b'1'..=b'9')))
    {
        return Err("P_PROCESS_REQUEST nonzero time option underflows to zero".into());
    }
    Ok(value)
}

fn request(args: &[OsString]) -> Result<Request<'_>> {
    let [kind, row, lo, hi, gap, nonce, optional @ ..] = args else {
        return Err("P_PROCESS_REQUEST expected fit|smooth ROW START_UTC_S END_UTC_S GAP_S|none NONCE [WIDTH]".into());
    };
    let span = AnalysisWindow {
        start_utc_s: decimal(lo)?,
        end_utc_s: decimal(hi)?,
        max_gap_s: if gap == "none" {
            None
        } else {
            Some(decimal(gap)?)
        },
    };
    if span.start_utc_s > span.end_utc_s
        || !(span.end_utc_s - span.start_utc_s).is_finite()
        || span.max_gap_s.is_some_and(|g| g <= 0.)
    {
        return Err("P_PROCESS_REQUEST invalid time window or analysis gap".into());
    }
    let nonce = text(nonce)?;
    if nonce.len() != 32
        || !nonce
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err("P_PROCESS_REQUEST malformed request nonce".into());
    }
    let method = match (text(kind)?, optional) {
        ("fit", []) => Method::Fit,
        ("smooth", [size]) => {
            let size = natural(size)?;
            if !(3..=MAX_SMOOTH_WINDOW).contains(&size) || size.is_multiple_of(2) {
                return Err("P_PROCESS_REQUEST smoothing width must be odd, 3..255".into());
            }
            Method::Smooth(size)
        }
        _ => return Err("P_PROCESS_REQUEST invalid method or extra options".into()),
    };
    Ok(Request {
        nonce,
        row: natural(row)?,
        span,
        method,
    })
}

fn bits(v: f64) -> String {
    format!(r#""{:016x}""#, v.to_bits())
}

fn maybe(v: Option<f64>) -> String {
    v.map_or_else(|| "null".into(), bits)
}

fn sample(key: SampleKey) -> String {
    format!(
        "[{},{},{}]",
        key.source.row,
        key.source.column,
        bits(key.time_s)
    )
}

fn scope(output: &mut String, scope: &ProcessingScope) -> std::fmt::Result {
    let counts = scope.counts;
    write!(
        output,
        r#","counts":{{"source":{},"outside":{},"observed":{},"suspect":{},"missing":{},"derived":{},"segments":{},"gap_splits":{}}},"segments":["#,
        counts.source,
        counts.outside_window,
        counts.observed,
        counts.suspect,
        counts.missing,
        counts.derived,
        counts.segments,
        counts.gap_splits
    )?;
    for (index, segment) in scope.segments.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        write!(
            output,
            "[{},{},{}]",
            sample(segment.first),
            sample(segment.last),
            segment.observed
        )?;
    }
    output.push(']');
    Ok(())
}

fn response(raw: &[u8], request: Request<'_>) -> Result<String> {
    use Method::{Fit, Smooth};
    let project = ScienceProject::decode(raw)?;
    let row = CaptureProcessingSeries::from_capture(project.capture(), request.row)
        .map_err(|err| err.to_string())?;
    if row.points().is_empty() || row.points().len() > MAX_SCIENCE_CAPTURE_TIMES {
        return Err("P_PROCESS_LIMIT invalid number of retained original samples".into());
    }
    let method = match request.method {
        Fit => LINE_FIT_METHOD,
        Smooth(_) => FULL_WINDOW_MEAN_METHOD,
    };
    let mut reply = format!(
        r#"{{"schema":1,"operation":"science-project-process","status":"computed","nonce":{},"row":{},"distance_m":{},"time_axis":"utc_unix_seconds","unit":{},"method":{},"start":{},"end":{},"max_gap":{},"raw":["#,
        quote(request.nonce),
        row.physical_row(),
        bits(row.distance_m()),
        quote(row.unit()),
        quote(method),
        bits(request.span.start_utc_s),
        bits(request.span.end_utc_s),
        maybe(request.span.max_gap_s),
    );
    let emit = |reply: &mut String| -> Result<()> {
        for (index, point) in row.points().iter().enumerate() {
            let (kind, raw) = match (point.point.reading, point.exclusion) {
                (Reading::Observed(v), None) => ("observed", Some(v)),
                (Reading::Suspect(v), Some(CaptureExclusion::Threshold)) => ("suspect", Some(v)),
                (Reading::Missing, Some(CaptureExclusion::Missing)) => ("missing", None),
                (Reading::Missing, Some(CaptureExclusion::MissingWithDisplayEstimate { .. })) => {
                    ("missing_display_only", None)
                }
                _ => return Err("P_PROCESS_CAPTURE_SOURCE unexpected original reading kind".into()),
            };
            if index != 0 {
                reply.push(',');
            }
            let inside =
                (request.span.start_utc_s..=request.span.end_utc_s).contains(&point.point.time_s);
            write!(
                reply,
                r#"[{},{},"{}",{},{}]"#,
                point.point.source.column,
                bits(point.point.time_s),
                kind,
                maybe(raw),
                inside,
            )
            .map_err(|e| e.to_string())?;
        }
        reply.push(']');
        Ok(())
    };
    // Build the complete result before publishing even the success prefix.
    // A rank/gap/precision error cannot expose half a result to the window.
    match request.method {
        Fit => {
            let fit = row.fit_line(request.span).map_err(|e| e.to_string())?;
            emit(&mut reply)?;
            scope(&mut reply, &fit.scope).map_err(|e| e.to_string())?;
            let (name, slope) = match fit.slope {
                FitSlope::ConstantRecord => ("constant_record", Some(0.)),
                FitSlope::Resolved(v) => ("resolved", Some(v)),
                FitSlope::BelowRoundoff => ("below_roundoff", None),
            };
            write!(
                reply,
                r#","fit":{{"slope_kind":"{name}","slope":{},"slope_roundoff":{},"anchor":{},"baseline":{},"offset":{},"rounded":{},"near_cancellation":{},"offset_below_roundoff":{},"rmse":{},"r_squared":{},"used":["#,
                maybe(slope),
                maybe(fit.slope_roundoff_per_s),
                bits(fit.anchor.time_s),
                bits(fit.anchor.original_baseline),
                bits(fit.anchor.fitted_offset),
                fit.anchor.combined_is_rounded,
                fit.anchor.combined_below_roundoff,
                fit.anchor.offset_below_roundoff,
                maybe(fit.rmse),
                maybe(fit.r_squared),
            )
            .map_err(|e| e.to_string())?;
            for (index, used) in fit.used.iter().enumerate() {
                if index != 0 {
                    reply.push(',');
                }
                write!(reply, "{}", used.source.column).map_err(|e| e.to_string())?;
            }
            reply.push_str("]}");
        }
        Smooth(width) => {
            let series = row
                .smooth_full_windows(request.span, width)
                .map_err(|e| e.to_string())?;
            emit(&mut reply)?;
            scope(&mut reply, &series.scope).map_err(|e| e.to_string())?;
            write!(reply, r#","width":{},"smooth":["#, series.window_points)
                .map_err(|e| e.to_string())?;
            for (index, point) in series.points.iter().enumerate() {
                if index != 0 {
                    reply.push(',');
                }
                let precision = match point.precision {
                    MeanPrecision::ConstantRecord => "constant_record",
                    MeanPrecision::Resolved => "resolved",
                    MeanPrecision::RoundedOrNearCancellation => "rounded",
                    MeanPrecision::RecoveredByExactSum => "exact_sum",
                };
                write!(
                    reply,
                    r#"[{},{},{},{},{},{},{},{},"{precision}"]"#,
                    point.segment,
                    point.first.source.column,
                    point.center.source.column,
                    point.last.source.column,
                    bits(point.first.time_s),
                    bits(point.center.time_s),
                    bits(point.last.time_s),
                    bits(point.mean),
                )
                .map_err(|e| e.to_string())?;
            }
            reply.push(']');
        }
    }
    reply.push_str("}\n");
    if reply.len() > WIRE_BYTES {
        return Err("P_PROCESS_LIMIT native science reply exceeds 512 KiB".into());
    }
    Ok(reply)
}

pub(super) fn execute(args: &[OsString]) -> Result<u8> {
    let req = request(args)?;
    let mut archive = Vec::new();
    std::io::stdin()
        .lock()
        .take(NATIVE_ARCHIVE_BYTES as u64 + 1)
        .read_to_end(&mut archive)
        .map_err(|e| format!("P_PROCESS_INPUT {e}"))?;
    if archive.len() > NATIVE_ARCHIVE_BYTES {
        return Err("P_PROCESS_LIMIT native archive exceeds 16 MiB".into());
    }
    let reply = response(&archive, req)?;
    std::io::stdout()
        .lock()
        .write_all(reply.as_bytes())
        .map_err(|e| format!("P_PROCESS_OUTPUT {e}"))?;
    Ok(0)
}
