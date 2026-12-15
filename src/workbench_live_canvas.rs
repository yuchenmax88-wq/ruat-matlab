//! Local, one-process/one-editor canvas worker. This is a transport
//! adapter only: model editing and GraphSession live in the shared module.
#[path = "workbench_hierarchy_authoring.rs"]
mod authoring;
#[path = "workbench_hierarchy_live.rs"]
mod hierarchy;
#[path = "graph_edit/session.rs"]
mod session;

use crate::report::quote;
use ruat::{
    Result,
    graph::SessionStatus,
    graph_document::{DOCUMENT_LIMIT, NodeId},
    limits,
};
use session::{NativeWave, Session, evaluate};
use std::{
    ffi::OsString,
    fmt::Write as _,
    io::{self, BufRead, Read, Write},
};

const PROTOCOL: &str = "ruat-canvas/1";
const HEADER_MAX: usize = 64; // Includes the terminating LF.
const REQUEST_MAX: usize = DOCUMENT_LIMIT + 16 * 1024;
const REPLY_MAX: usize = 8 * 1024 * 1024;

fn decimal(text: &str) -> Option<u64> {
    if text.is_empty()
        || (text.len() > 1 && text.starts_with('0'))
        || !text.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    text.parse().ok()
}

fn request_header(input: &mut impl BufRead, previous: u64) -> Result<Option<(u64, usize)>> {
    let mut header = Vec::with_capacity(HEADER_MAX + 1);
    let read = input
        .take((HEADER_MAX + 1) as u64)
        .read_until(b'\n', &mut header)
        .map_err(|e| format!("P_LIVE_CANVAS_FRAME read header: {e}"))?;
    if read == 0 {
        return Ok(None);
    }
    if read > HEADER_MAX || header.pop() != Some(b'\n') {
        return Err("P_LIVE_CANVAS_FRAME oversized or truncated header".into());
    }
    let text =
        std::str::from_utf8(&header).map_err(|_| "P_LIVE_CANVAS_FRAME header is not ASCII")?;
    let mut parts = text.split(' ');
    let (Some(PROTOCOL), Some(id), Some(len), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("P_LIVE_CANVAS_FRAME expected ruat-canvas/1 ID LENGTH LF".into());
    };
    let id = decimal(id).ok_or("P_LIVE_CANVAS_FRAME invalid request ID")?;
    if previous.checked_add(1) != Some(id) {
        return Err("P_LIVE_CANVAS_FRAME request ID must start at 1 and increase by one".into());
    }
    let len = decimal(len).ok_or("P_LIVE_CANVAS_FRAME invalid request byte length")?;
    if len > REQUEST_MAX as u64 {
        return Err("P_LIVE_CANVAS_FRAME request exceeds byte limit".into());
    }
    Ok(Some((id, len as usize)))
}

// Native-only declared geometry. Generic snapshot and WASM keep their
// existing compiled-or-unknown counts and whole-graph diagnostics.
fn port_shapes(session: &Session) -> String {
    let rows = session
        .document()
        .declared_port_counts()
        .map(|(id, counts)| match counts {
            Some((inputs, outputs)) => {
                format!(r#"{{"id":{},"inputs":{inputs},"outputs":{outputs}}}"#, id.0)
            }
            None => format!(r#"{{"id":{},"inputs":-1,"outputs":-1}}"#, id.0),
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"schema":1,"nodes":[{rows}]}}"#)
}

const WAVE_ROWS: usize = 512;
const WAVE_PAGE_BYTES: usize = 384 * 1024;

fn wave_headers(wave: &NativeWave<'_>) -> Result<String> {
    // Graph compilation checks these same source limits. This adapter's
    // checks protect the page budget if the engine limits change later.
    if wave.channels.is_empty() || wave.channels.len() > limits::CHANNELS.min(12) {
        return Err("D_PAGE too many or no waveform channels".into());
    }
    let mut headers = String::new();
    for (index, channel) in wave.channels.iter().enumerate() {
        if channel.name.len() > 48
            || channel.unit.len() > 96
            || channel.values.len() != wave.times.len()
        {
            return Err("D_PAGE unsupported waveform shape or metadata".into());
        }
        if index != 0 {
            headers.push(',');
        }
        write!(
            headers,
            r#"{{"name":{},"unit":{}}}"#,
            quote(channel.name),
            quote(channel.unit)
        )
        .map_err(|_| "D_PAGE could not encode headers")?;
    }
    Ok(headers)
}

fn wave_cells(
    output: &mut String,
    wave: &NativeWave<'_>,
    start: usize,
    next: usize,
    bits: bool,
) -> Result<()> {
    for (relative, time) in wave.times[start..next].iter().enumerate() {
        let index = start + relative;
        if relative != 0 {
            output.push(',');
        }
        output.push('[');
        for (column, value) in std::iter::once(*time)
            .chain(wave.channels.iter().map(|trace| trace.values[index]))
            .enumerate()
        {
            if !value.is_finite() {
                return Err("D_PAGE non-finite number in observable waveform".into());
            }
            if column != 0 {
                output.push(',');
            }
            if bits {
                write!(output, "\"{:016x}\"", value.to_bits())
            } else {
                write!(output, "\"{value:.17e}\"")
            }
            .map_err(|_| "D_PAGE could not encode sample")?;
        }
        output.push(']');
    }
    Ok(())
}

fn wave_page(session: &Session, start: &str, limit: &str) -> Result<String> {
    let start = decimal(start)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("D_PAGE expected a canonical non-negative row offset")?;
    let limit = decimal(limit)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (1..=WAVE_ROWS).contains(n))
        .ok_or("D_PAGE expected a canonical row limit in 1..512")?;
    let wave = session.native_wave()?;
    let committed = wave.times.len();
    if start > committed {
        return Err("D_PAGE row offset exceeds committed rows".into());
    }
    let next = start + limit.min(committed - start);
    let status = match wave.status {
        SessionStatus::Paused => "paused",
        SessionStatus::Running => "running",
        SessionStatus::Finished => "finished",
        SessionStatus::Failed => "failed",
    };
    let headers = wave_headers(&wave)?;
    // One time plus <=12 channels, <=512 rows: under 330 KiB even
    // with escaping all UTF-8/control metadata conservatively. Trust
    // neither decimal parsing in Windows .NET nor caller-side rounding.
    let mut output = format!(
        r#"{{"schema":1,"phase":"{}","status":"{status}","committed":{committed},"start":{start},"next":{next},"channels":[{headers}],"rows":["#,
        wave.phase,
    );
    wave_cells(&mut output, &wave, start, next, false)?;
    output.push_str(r#"],"bits":["#);
    wave_cells(&mut output, &wave, start, next, true)?;
    output.push_str("]}");
    if output.len() > WAVE_PAGE_BYTES {
        return Err("D_PAGE encoded page exceeds byte limit".into());
    }
    Ok(output)
}

fn seal_wave(session: &mut Session) -> Result<String> {
    let wave = session
        .native_wave()
        .map_err(|_| "D_LIVE no current simulation")?;
    if wave.phase != "live" || wave.status != SessionStatus::Finished {
        return Err("D_LIVE no unsealed successfully completed simulation".into());
    }
    let headers = wave_headers(&wave)?;
    let run = session.native_seal()?;
    Ok(format!(
        r#"{{"schema":1,"status":"finished","committed":{},"solver":{},"accepted":{},"rejected":{},"eventCount":{},"channels":[{headers}]}}"#,
        run.waves.time().len(),
        quote(run.solver.name()),
        run.accepted,
        run.rejected,
        run.events.len(),
    ))
}

const DUPLICATE_COMMAND_BYTES: usize = 6 * 1024;
const DUPLICATE_SELECTION: usize = 512;

fn signed_decimal(text: &str) -> Option<i32> {
    let magnitude = text.strip_prefix('-');
    if magnitude == Some("0") {
        return None;
    }
    decimal(magnitude.unwrap_or(text))?;
    text.parse().ok()
}

fn duplicate<'a>(
    session: &mut Session,
    command_bytes: usize,
    mut fields: impl Iterator<Item = &'a str>,
) -> Result<String> {
    if command_bytes > DUPLICATE_COMMAND_BYTES {
        return Err("D_DUPLICATE_SELECTION command exceeds 6 KiB".into());
    }
    let dx = fields
        .next()
        .and_then(signed_decimal)
        .ok_or("D_DUPLICATE_SELECTION expected canonical i32 x offset")?;
    let dy = fields
        .next()
        .and_then(signed_decimal)
        .ok_or("D_DUPLICATE_SELECTION expected canonical i32 y offset")?;
    let mut ids = Vec::new();
    for field in fields {
        if ids.len() == DUPLICATE_SELECTION {
            return Err("D_DUPLICATE_SELECTION at most 512 selected nodes".into());
        }
        let id = decimal(field)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&id| id != 0)
            .ok_or("D_DUPLICATE_SELECTION expected nonzero canonical u32 node ID")?;
        ids.push(NodeId(id));
    }

    let receipt = session.native_duplicate(&ids, dx, dy)?;
    // JSON sizes are bounded by the document caps (512 nodes, 4096
    // connections, 64 events, 48-byte labels). The response contains
    // only the receipt, so neither the picture nor a simulation is
    // built here; callers can request the regular snapshot independently.
    let nodes = receipt
        .nodes
        .iter()
        .map(|(source, copy)| format!(r#"{{"source":{},"copy":{}}}"#, source.0, copy.0))
        .collect::<Vec<_>>()
        .join(",");
    let wires = receipt
        .connections
        .iter()
        .map(|(source, copy)| format!(r#"{{"source":{},"copy":{}}}"#, source.0, copy.0))
        .collect::<Vec<_>>()
        .join(",");
    let events = receipt
        .events
        .iter()
        .map(|(source, copy)| format!(r#"{{"source":{},"copy":{}}}"#, quote(source), quote(copy)))
        .collect::<Vec<_>>()
        .join(",");
    let ids_json = |ids: Vec<ruat::graph_document::ConnectionId>| {
        ids.iter()
            .map(|id| id.0.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let incoming = ids_json(receipt.omitted_incoming);
    let outgoing = ids_json(receipt.omitted_outgoing);
    Ok(format!(
        r#"{{"schema":1,"nodes":[{nodes}],"connections":[{wires}],"events":[{events}],"omittedIncoming":[{incoming}],"omittedOutgoing":[{outgoing}]}}"#
    ))
}

fn evaluate_native(session: &mut Session, command: &str) -> Result<String> {
    let mut fields = command.split('\0');
    match fields.next() {
        Some("native-port-shapes") if fields.next().is_none() => Ok(port_shapes(session)),
        Some("native-duplicate") => duplicate(session, command.len(), fields),
        Some("native-wave-page") => match (fields.next(), fields.next(), fields.next()) {
            (Some(start), Some(limit), None) => wave_page(session, start, limit),
            _ => Err("D_PAGE expected native-wave-page NUL start NUL limit".into()),
        },
        Some("native-live-seal") if fields.next().is_none() => seal_wave(session),
        Some("native-live-stop") if fields.next().is_none() => {
            session.native_stop();
            Ok(r#"{"schema":1,"status":"stopped"}"#.to_owned())
        }
        Some("native-live-seal" | "native-live-stop") => {
            Err("D_LIVE native command takes no arguments".into())
        }
        _ => evaluate(session, command),
    }
}

fn worker(mut input: impl BufRead, mut output: impl Write, typed: bool) -> Result<()> {
    let mut hierarchy = typed.then(hierarchy::HierarchySession::default);
    let mut flat = (!typed).then(Session::default);
    let mut offer: Option<authoring::GroupOffer> = None;
    let mut previous = 0;
    while let Some((id, size)) = request_header(&mut input, previous)? {
        let mut payload = vec![0; size];
        input
            .read_exact(&mut payload)
            .map_err(|e| format!("P_LIVE_CANVAS_FRAME could not read complete request: {e}"))?;
        let command = std::str::from_utf8(&payload)
            .map_err(|_| "P_LIVE_CANVAS_FRAME request must be UTF-8")?;
        let mut promote = None;
        let result = if let Some(typed) = &mut hierarchy {
            typed.evaluate(command)
        } else {
            // These private native commands never reach the generic flat
            // transport or its browser counterpart. One editor owns the pipe.
            let mut fields = command.split('\0');
            match (fields.next(), flat.as_mut()) {
                (Some("h-group-preview"), Some(editor)) => {
                    match (fields.next(), fields.next(), fields.next()) {
                        (Some(selected), Some(guid), None) => {
                            offer = None;
                            authoring::GroupOffer::preview(editor.document(), id, selected, guid)
                                .map(|(next, frame)| {
                                    offer = Some(next);
                                    frame
                                })
                        }
                        _ => Err("H2_EDIT_CUT malformed group preview".into()),
                    }
                }
                (Some("h-group-cancel"), Some(_)) => {
                    let selected = fields.next().and_then(decimal);
                    if fields.next().is_some()
                        || selected.is_none()
                        || offer.as_ref().map(|item| item.id) != selected
                    {
                        Err("H2_EDIT_REVISION no such active group offer".into())
                    } else {
                        offer = None;
                        Ok(r#"{"schema":1,"cancelled":true}"#.into())
                    }
                }
                (Some("h-promote"), Some(editor)) => (|| {
                    let selected = fields
                        .next()
                        .and_then(decimal)
                        .ok_or("H2_EDIT_REVISION missing group offer")?;
                    if fields.next().is_some() || editor.native_running() {
                        return Err("H2_EDIT_REVISION pause the flat solver before promoting the exact group offer".into());
                    }
                    let approved = offer
                        .as_ref()
                        .ok_or("H2_EDIT_REVISION no current group offer")?;
                    let canvas = approved.materialize(editor.document(), selected)?;
                    let (next, frame) = hierarchy::HierarchySession::promoted(canvas)?;
                    // Stage success outside the active flat-editor borrow.
                    promote = Some(next);
                    Ok(frame)
                })(),
                (_, Some(editor)) => {
                    // Even a read ends the one held authoring continuation.
                    // A flat edit followed by Undo must never revive a cut.
                    offer = None;
                    evaluate_native(editor, command)
                }
                (_, None) => Err("H2_EDIT_OWNER no accepted worker editor".into()),
            }
        };
        let (status, reply) = match result {
            Ok(reply) => ("ok", reply),
            Err(message) => (
                "error",
                format!(r#"{{"requestError":{}}}"#, quote(&message)),
            ),
        };
        // Bounded even if a future Session operation grows beyond the current
        // CSV/document budgets. In that case, fail before writing a header.
        if reply.len() > REPLY_MAX {
            return Err("P_LIVE_CANVAS_FRAME reply exceeds byte limit".into());
        }
        if let Some(next) = promote {
            // Commit one typed authority only after building a bounded
            // accepted frame; permanently retire the flat editor in this pipe.
            hierarchy = Some(next);
            flat = None;
            offer = None;
        }
        writeln!(output, "{PROTOCOL} {id} {status} {}", reply.len())
            .and_then(|()| output.write_all(reply.as_bytes()))
            .and_then(|()| output.flush())
            .map_err(|e| format!("P_LIVE_CANVAS_FRAME write reply: {e}"))?;
        previous = id;
    }
    Ok(())
}

pub(super) fn execute(args: &[OsString]) -> u8 {
    let result = match args {
        [] => worker(io::stdin().lock(), io::stdout().lock(), false),
        [flag] if flag == "--hierarchy" => worker(io::stdin().lock(), io::stdout().lock(), true),
        _ => Err("P_LIVE_CANVAS_FRAME workbench live-canvas takes no arguments".into()),
    };
    match result {
        Ok(()) => 0,
        Err(message) => {
            // stdout is reserved for complete replies. Do not use the
            // top-level CLI JSON error path on a malformed worker frame.
            let _ = writeln!(io::stderr().lock(), "{message}");
            2
        }
    }
}
