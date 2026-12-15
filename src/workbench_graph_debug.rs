//! One live, in-memory signal graph per offline process.
use crate::report;
use ruat::{
    Result,
    graph::{BoundaryKind, GRAPH_LIMIT, Graph, GraphSession, SessionStatus},
};
use std::io::{self, BufRead, Read, Write};

const COMMAND_LIMIT: usize = 64;
const ADVANCE_LIMIT: usize = 16;

fn line(input: &mut impl BufRead) -> Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let n = input
        .take((COMMAND_LIMIT + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(None);
    }
    if n > COMMAND_LIMIT || bytes.pop() != Some(b'\n') {
        return Err("invalid or oversized graph debugger command".into());
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    Ok(Some(bytes))
}

fn decimal(token: &str) -> Result<usize> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return Err("expected a graph debugger decimal index".into());
    }
    token
        .parse()
        .map_err(|_| "graph debugger index out of range".into())
}

fn values(session: &GraphSession, index: usize) -> String {
    session
        .channels()
        .map(|c| {
            // A previously committed index has one value per Scope. Retain
            // exact decimal strings for the native UI and test oracle.
            format!(
                r#"{{"name":{},"unit":{},"value":{}}}"#,
                report::quote(c.name),
                report::quote(c.unit),
                report::quote(&c.values[index].to_string()),
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn snapshot(session: &GraphSession) -> String {
    let status = match session.status() {
        SessionStatus::Paused => "paused",
        SessionStatus::Running => "running",
        SessionStatus::Finished => "finished",
        SessionStatus::Failed => "failed",
    };
    let boundary = session.latest().map_or_else(
        || "null".into(),
        |b| {
            let kind = if b.kind == BoundaryKind::Calendar { "calendar" } else { "event" };
            format!(
                r#"{{"index":{},"time_s":{},"kind":"{kind}","events":{},"accepted":{},"rejected":{}}}"#,
                b.index, report::quote(&b.time.to_string()), b.events, b.accepted_steps, b.rejected_steps,
            )
        },
    );
    let scopes = session
        .latest()
        .map_or_else(String::new, |b| values(session, b.index));
    let error = session
        .failure()
        .map_or_else(|| "null".into(), report::quote);
    format!(
        r#"{{"schema":1,"operation":"graph-debug","status":"{status}","solver":{},"boundary":{boundary},"scopes":[{scopes}],"event_count":{},"remaining_work":{},"error":{error}}}"#,
        report::quote(session.solver().name()),
        session.events().len(),
        session.remaining_work()
    )
}

fn send(out: &mut impl Write, message: &str) -> Result<()> {
    writeln!(out, "{message}")
        .and_then(|()| out.flush())
        .map_err(|e| e.to_string())
}

pub fn execute() -> Result<u8> {
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let first = line(&mut input)?.ok_or("missing graph debugger source length")?;
    let bytes = decimal(std::str::from_utf8(&first).map_err(|_| "invalid source length")?)?;
    if bytes == 0 || bytes > GRAPH_LIMIT {
        return Err("graph debugger source exceeds the 256 KiB graph limit".into());
    }
    let mut src = vec![0u8; bytes];
    input
        .read_exact(&mut src)
        .map_err(|_| "truncated graph debugger source")?;
    let graph = Graph::parse(std::str::from_utf8(&src).map_err(|_| "debug source must be UTF-8")?)?;
    let mut session = GraphSession::new(graph)?;
    send(&mut out, &snapshot(&session))?;
    while let Some(raw) = line(&mut input)? {
        let text = std::str::from_utf8(&raw).map_err(|_| "invalid debugger command")?;
        let cmd: Vec<_> = text.split_ascii_whitespace().collect();
        let result = match cmd.as_slice() {
            ["quit"] => return Ok(0),
            ["status"] => Ok(()),
            ["step"] => session.step().map(|_| ()),
            ["pause"] => {
                session.pause();
                Ok(())
            }
            ["resume"] => session.resume(),
            ["advance", n] => {
                let n = decimal(n)?;
                if !(1..=ADVANCE_LIMIT).contains(&n) {
                    return Err("advance is limited to 1..16 committed boundaries".into());
                }
                (0..n).try_for_each(|_| session.advance().map(|_| ()))
            }
            ["sample", n] => {
                let index = decimal(n)?;
                let time = session
                    .times()
                    .get(index)
                    .ok_or("sample is not committed")?;
                send(
                    &mut out,
                    &format!(
                        r#"{{"schema":1,"operation":"graph-debug-sample","index":{index},"time_s":{},"scopes":[{}]}}"#,
                        report::quote(&time.to_string()),
                        values(&session, index)
                    ),
                )?;
                continue;
            }
            _ => return Err("unsupported graph debugger command".into()),
        };
        if session.status() != SessionStatus::Failed {
            result?;
        }
        send(&mut out, &snapshot(&session))?;
    }
    Ok(0)
}
