//! Shared in-process canvas command session. Adapters own framing, buffers,
//! transport limits, and error envelopes; this module knows no UI or I/O.
use ruat::{
    Result,
    graph::{BoundaryKind, GraphRun, GraphSession, SessionStatus},
    graph_document::{
        ConnectionId, DraftTarget, Edit, Editor, GraphDocument, NodeId, PortId, PortSide, Position,
    },
    report::quote,
};

pub(super) struct Session {
    editor: Editor,
    result: Option<GraphRun>,
    live: Option<GraphSession>,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            editor: Editor::new(GraphDocument::default()),
            result: None,
            live: None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Session {
    pub(super) fn document(&self) -> &GraphDocument {
        self.editor.document()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct NativeWave<'a> {
    pub(super) phase: &'static str,
    pub(super) status: SessionStatus,
    pub(super) times: &'a [f64],
    pub(super) channels: Vec<ruat::graph::SessionChannel<'a>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Session {
    /// Borrow exactly the completely published prefix, even after a
    /// later numerical failure. No copy of the channel samples is needed.
    pub(super) fn native_wave(&self) -> Result<NativeWave<'_>> {
        if let Some(live) = &self.live {
            return Ok(NativeWave {
                phase: "live",
                status: live.status(),
                times: live.times(),
                channels: live.channels().collect(),
            });
        }
        if let Some(run) = &self.result {
            return Ok(NativeWave {
                phase: "result",
                status: SessionStatus::Finished,
                times: run.waves.time(),
                channels: run
                    .waves
                    .channels()
                    .iter()
                    .map(|trace| ruat::graph::SessionChannel {
                        name: &trace.name,
                        unit: &trace.unit,
                        values: &trace.values,
                    })
                    .collect(),
            });
        }
        Err("D_RESULT no current waveform".into())
    }

    /// Hand off the completed run exactly once, without generating a
    /// preview or running the graph again.
    pub(super) fn native_seal(&mut self) -> Result<&GraphRun> {
        let live = self.live.as_ref().ok_or("D_LIVE no current simulation")?;
        if live.status() != SessionStatus::Finished {
            return Err("D_LIVE simulation has not completed successfully".into());
        }
        let run = self
            .live
            .take()
            .ok_or("D_LIVE no current simulation")?
            .into_run()?;
        Ok(self.result.insert(run))
    }

    // The frozen integration-test oracle includes this file by path
    // and intentionally exercises only the earlier, generic commands.
    #[cfg_attr(test, allow(dead_code))]
    pub(super) fn native_duplicate(
        &mut self,
        ids: &[NodeId],
        dx: i32,
        dy: i32,
    ) -> Result<ruat::graph_document::DuplicateReceipt> {
        if self
            .live
            .as_ref()
            .is_some_and(|run| run.status() == SessionStatus::Running)
        {
            return Err("D_LIVE_BUSY pause or stop the current simulation before copying".into());
        }
        let receipt = self.editor.duplicate_subgraph(ids, dx, dy)?;
        // Invalidation follows the successful editor transaction only.
        // The draft now belongs to this worker, not to a published file.
        self.live = None;
        self.result = None;
        Ok(receipt)
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(super) fn native_running(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| live.status() == SessionStatus::Running)
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(super) fn native_start_graph(&mut self, graph: ruat::graph::Graph) -> Result<String> {
        if self.native_running() {
            return Err("D_LIVE pause or stop the current run first".into());
        }
        let session = GraphSession::new(graph)?;
        let status = live_snapshot(&session);
        self.live = Some(session);
        self.result = None;
        Ok(status)
    }

    pub(super) fn native_stop(&mut self) {
        self.live = None;
        self.result = None;
    }
}

fn integer<T: std::str::FromStr>(value: &str) -> Result<T> {
    value.parse().map_err(|_| "D_UI expected integer".into())
}
fn words(value: &str) -> Vec<String> {
    value.split_whitespace().map(str::to_owned).collect()
}
fn snapshot(editor: &Editor) -> String {
    let doc = editor.document();
    let graph = doc.compile();
    let shapes = graph.as_ref().ok().map(|graph| {
        graph
            .blocks()
            .map(|d| (d.id.as_str(), (d.inputs.len(), d.outputs.len())))
            .collect::<std::collections::BTreeMap<_, _>>()
    });
    let nodes = doc.nodes().map(|n| {
        let shape = shapes.as_ref().and_then(|all| all.get(n.name.as_str()).copied());
        format!(r#"{{"id":{},"name":{},"kind":{},"unit":{},"args":{},"x":{},"y":{},"inputs":{},"outputs":{}}}"#,
            n.id.0, quote(&n.name), quote(&n.kind), quote(&n.unit), quote(&n.args.join(" ")),
            n.position.x, n.position.y, shape.map_or(-1, |v| v.0 as i32), shape.map_or(-1, |v| v.1 as i32))
    }).collect::<Vec<_>>().join(",");
    let wires = doc
        .connections()
        .map(|w| {
            format!(
                r#"{{"id":{},"from":{},"output":{},"to":{},"input":{}}}"#,
                w.id.0, w.from.node.0, w.from.index, w.to.node.0, w.to.index
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let (error, target, port, related) = graph.err().map_or_else(
        || {
            (
                "null".to_string(),
                "null".to_string(),
                "null".to_string(),
                String::new(),
            )
        },
        |e| {
            let target = e.target.map_or_else(
                || "null".to_string(),
                |item| {
                    let (kind, id) = match item {
                        DraftTarget::Node(id) | DraftTarget::Event(id) => ("node", id.0),
                        DraftTarget::Connection(id) => ("wire", id.0),
                        DraftTarget::Time => ("time", 0),
                        DraftTarget::Solver => ("solver", 0),
                    };
                    format!(r#"{{"kind":"{kind}","id":{id}}}"#)
                },
            );
            let port = e.port.map_or_else(
                || "null".to_string(),
                |p| {
                    let side = if p.side == PortSide::Input {
                        "input"
                    } else {
                        "output"
                    };
                    format!(
                        r#"{{"node":{},"side":"{side}","index":{}}}"#,
                        p.node.0, p.index
                    )
                },
            );
            let related = e
                .related_wires
                .iter()
                .map(|id| id.0.to_string())
                .collect::<Vec<_>>()
                .join(",");
            (quote(&e.diagnostic.detail), target, port, related)
        },
    );

    let (dt, end) = doc.time().unwrap_or(("", ""));
    let solver = doc.solver().map(|v| v.join(" ")).unwrap_or_default();
    format!(
        r#"{{"nodes":[{nodes}],"wires":[{wires}],"dt":{},"end":{},"solver":{},"error":{error},"target":{target},"port":{port},"relatedWires":[{related}],"undo":{},"redo":{}}}"#,
        quote(dt),
        quote(end),
        quote(&solver),
        editor.can_undo(),
        editor.can_redo()
    )
}
const CSV_CELLS: usize = 250_000;

fn summarize(run: &GraphRun) -> String {
    let times = run.waves.time();
    let stride = times.len().div_ceil(1200);
    let channels = run
        .waves
        .channels()
        .iter()
        .map(|channel| {
            let mut samples = times
                .iter()
                .zip(&channel.values)
                .step_by(stride)
                .collect::<Vec<_>>();
            if !(times.len() - 1).is_multiple_of(stride) {
                samples.push((&times[times.len() - 1], &channel.values[times.len() - 1]));
            }
            let samples = samples
                .into_iter()
                .map(|(t, y)| format!("[{t},{y}]"))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                r#"{{"name":{},"unit":{},"points":[{samples}]}}"#,
                quote(&channel.name),
                quote(&channel.unit)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"run":{},"channels":[{channels}],"csvAvailable":{}}}"#,
        run.json(),
        csv_available(run),
    )
}

fn csv_available(run: &GraphRun) -> bool {
    run.waves.time().len() * (run.waves.channels().len() + 1) <= CSV_CELLS
}

fn result_csv(run: &GraphRun) -> Result<String> {
    // Same waveform schema as the engine CSV. Scientific notation both
    // round-trips and bounds every finite field (even subnormals) to 25 bytes.
    if !csv_available(run) {
        return Err(
            "D_LIMIT result too large for browser CSV; export the strict graph and use the CLI"
                .into(),
        );
    }
    use std::fmt::Write;
    let mut csv = String::from("time_s");
    for trace in run.waves.channels() {
        let _ = write!(csv, ",{}_{}", trace.name, trace.unit);
    }
    csv.push('\n');
    for (index, time) in run.waves.time().iter().enumerate() {
        let _ = write!(csv, "{time:.17e}");
        for trace in run.waves.channels() {
            let _ = write!(csv, ",{:.17e}", trace.values[index]);
        }
        csv.push('\n');
    }
    Ok(format!(r#"{{"text":{}}}"#, quote(&csv)))
}

fn record(run: &GraphRun, channel: usize, index: usize) -> Result<String> {
    let trace = run
        .waves
        .channels()
        .get(channel)
        .ok_or("D_RESULT unknown result channel")?;
    let time = *run
        .waves
        .time()
        .get(index)
        .ok_or("D_RESULT sample index out of bounds")?;
    let value = trace.values[index];
    Ok(format!(
        r#"{{"index":{index},"time":{time},"timeText":{},"value":{value},"valueText":{},"name":{},"unit":{}}}"#,
        quote(&time.to_string()),
        quote(&value.to_string()),
        quote(&trace.name),
        quote(&trace.unit)
    ))
}

fn live_snapshot(session: &GraphSession) -> String {
    let status = match session.status() {
        SessionStatus::Paused => "paused",
        SessionStatus::Running => "running",
        SessionStatus::Finished => "finished",
        SessionStatus::Failed => "failed",
    };
    let boundary = session.latest().map_or_else(|| "null".to_string(), |step| {
        let kind = if step.kind == BoundaryKind::Calendar { "calendar" } else { "event" };
        format!(
            r#"{{"index":{},"time":{},"timeText":{},"kind":"{kind}","events":{},"accepted":{},"rejected":{}}}"#,
            step.index, step.time, quote(&step.time.to_string()), step.events,
            step.accepted_steps, step.rejected_steps
        )
    });
    let channels = session
        .channels()
        .filter_map(|channel| {
            let value = channel.values.last()?;
            Some(format!(
                r#"{{"name":{},"unit":{},"value":{value},"valueText":{}}}"#,
                quote(channel.name),
                quote(channel.unit),
                quote(&value.to_string())
            ))
        })
        .collect::<Vec<_>>()
        .join(",");
    let ticks = session
        .ticks()
        .map(|(name, values)| format!("{}:{}", quote(name), values.len()))
        .collect::<Vec<_>>()
        .join(",");
    let events = session.events();
    let recent = events[events.len().saturating_sub(8)..]
        .iter()
        .map(|event| {
            format!(
                r#"{{"id":{},"time":{},"timeText":{},"before":{},"after":{}}}"#,
                quote(&event.id),
                event.time,
                quote(&event.time.to_string()),
                event.before,
                event.after
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let error = session.failure().map_or_else(|| "null".to_string(), quote);
    format!(
        r#"{{"status":"{status}","solver":{},"boundary":{boundary},"channels":[{channels}],"ticks":{{{ticks}}},"events":[{recent}],"eventCount":{},"work":{},"error":{error}}}"#,
        quote(session.solver().name()),
        events.len(),
        session.remaining_work()
    )
}

pub(super) fn evaluate(state: &mut Session, command: &str) -> Result<String> {
    let editor = &mut state.editor;
    let input: Vec<_> = command.split('\0').collect();
    let edit = match input.as_slice() {
        ["load", text] => {
            let document = if text
                .trim_start_matches('\u{feff}')
                .trim_start()
                .starts_with("ruat-graph-document")
            {
                GraphDocument::parse(text)?
            } else {
                GraphDocument::import_graph(text)?
            };
            *editor = Editor::new(document);
            state.result = None;
            state.live = None;
            return Ok(snapshot(editor));
        }
        ["new"] => {
            *editor = Editor::new(GraphDocument::default());
            state.result = None;
            state.live = None;
            return Ok(snapshot(editor));
        }
        ["snapshot"] => return Ok(snapshot(editor)),
        ["undo"] => {
            editor.undo();
            state.result = None;
            state.live = None;
            return Ok(snapshot(editor));
        }
        ["redo"] => {
            editor.redo();
            state.result = None;
            state.live = None;
            return Ok(snapshot(editor));
        }
        ["save"] => {
            return Ok(format!(
                r#"{{"text":{}}}"#,
                quote(&editor.document().encode())
            ));
        }
        ["export"] => {
            let graph = editor
                .document()
                .export_graph()
                .map_err(|e| e.to_string())?;
            return Ok(format!(r#"{{"text":{}}}"#, quote(&graph)));
        }
        ["live-new"] => {
            state.live = None;
            state.result = None;
            let graph = editor.document().compile().map_err(|e| e.to_string())?;
            let session = GraphSession::new(graph)?;
            let summary = live_snapshot(&session);
            state.live = Some(session);
            return Ok(summary);
        }
        ["live-status" | "live-step" | "live-advance" | "live-resume" | "live-pause"] => {
            let session = state.live.as_mut().ok_or("D_LIVE no current simulation")?;
            let result = match input[0] {
                "live-step" => session.step().map(|_| ()),
                "live-advance" => session.advance().map(|_| ()),
                "live-resume" => session.resume(),
                "live-pause" => {
                    session.pause();
                    Ok(())
                }
                _ => Ok(()),
            };
            if session.status() != SessionStatus::Failed {
                result?;
            }
            return Ok(live_snapshot(session));
        }
        ["live-result"] => {
            let session = state.live.as_ref().ok_or("D_LIVE no current simulation")?;
            if session.status() != SessionStatus::Finished {
                return Err("D_LIVE simulation has not completed".into());
            }
            let run = state
                .live
                .take()
                .ok_or("D_LIVE no current simulation")?
                .into_run()?;
            let summary = summarize(&run);
            state.result = Some(run);
            return Ok(summary);
        }

        ["run"] => {
            state.result = None;
            state.live = None;
            let run = editor
                .document()
                .compile()
                .map_err(|e| e.to_string())?
                .run()?;
            let summary = summarize(&run);
            state.result = Some(run);
            return Ok(summary);
        }
        ["sample", channel, index] => {
            let run = state
                .result
                .as_ref()
                .ok_or("D_RESULT no current computed result")?;
            return record(run, integer(channel)?, integer(index)?);
        }
        ["seek", channel, time] => {
            let run = state
                .result
                .as_ref()
                .ok_or("D_RESULT no current computed result")?;
            let time: f64 = time.parse().map_err(|_| "D_RESULT expected finite time")?;
            if !time.is_finite() {
                return Err("D_RESULT expected finite time".into());
            }
            let index = run
                .waves
                .time()
                .partition_point(|&t| t <= time)
                .saturating_sub(1);
            return record(run, integer(channel)?, index);
        }
        ["csv"] => {
            let run = state
                .result
                .as_ref()
                .ok_or("D_RESULT no current computed result")?;
            return result_csv(run);
        }

        ["add", name, kind, unit, args, x, y] => Edit::AddNode {
            name: (*name).into(),
            kind: (*kind).into(),
            unit: (*unit).into(),
            args: words(args),
            position: Position {
                x: integer(x)?,
                y: integer(y)?,
            },
        },
        ["move", id, x, y, grid] => Edit::MoveNode {
            id: NodeId(integer(id)?),
            position: Position {
                x: integer(x)?,
                y: integer(y)?,
            }
            .snap(integer(grid)?)?,
        },
        ["rename", id, name] => Edit::RenameNode {
            id: NodeId(integer(id)?),
            name: (*name).into(),
        },
        ["configure", id, unit, args] => Edit::ConfigureNode {
            id: NodeId(integer(id)?),
            unit: (*unit).into(),
            args: words(args),
        },
        ["remove", id] => Edit::RemoveNode {
            id: NodeId(integer(id)?),
        },
        ["wire", source, output, target, input] => Edit::Connect {
            from: PortId::output(NodeId(integer(source)?), integer(output)?),
            to: PortId::input(NodeId(integer(target)?), integer(input)?),
        },
        ["disconnect", id] => Edit::Disconnect {
            id: ConnectionId(integer(id)?),
        },
        ["time", dt, end] => Edit::SetTime(Some(((*dt).into(), (*end).into()))),
        ["solver", spec] => Edit::SetSolver((!spec.trim().is_empty()).then(|| words(spec))),
        _ => return Err("D_UI unknown canvas command".into()),
    };
    editor.apply(edit)?;
    state.result = None;
    state.live = None;
    Ok(snapshot(editor))
}
