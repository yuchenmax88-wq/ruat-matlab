//! Editable graph documents. Only the existing Graph compiler decides executable
//! semantics; a saved document may deliberately contain an incomplete draft.
use crate::{Result, diagnostic::Diagnostic, graph::Graph, identifier};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;

mod duplicate;
pub use duplicate::DuplicateReceipt;

#[doc(hidden)]
pub mod subsystem;

pub const DOCUMENT_LIMIT: usize = 384 * 1024;
const NODE_LIMIT: usize = 512;
const WIRE_LIMIT: usize = 4096;
const HISTORY_LIMIT: usize = 32;
const COORD_LIMIT: i32 = 1_000_000;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct NodeId(pub u32);
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ConnectionId(pub u32);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortSide {
    Input,
    Output,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PortId {
    pub node: NodeId,
    pub side: PortSide,
    pub index: u16,
}
impl PortId {
    pub fn input(node: NodeId, index: u16) -> Self {
        Self {
            node,
            side: PortSide::Input,
            index,
        }
    }
    pub fn output(node: NodeId, index: u16) -> Self {
        Self {
            node,
            side: PortSide::Output,
            index,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}
impl Position {
    fn validate(self) -> Result<()> {
        if !(-COORD_LIMIT..=COORD_LIMIT).contains(&self.x)
            || !(-COORD_LIMIT..=COORD_LIMIT).contains(&self.y)
        {
            return Err("D_POSITION layout coordinates out of range".into());
        }
        Ok(())
    }
    /// Snap a drag endpoint in world coordinates; ties snap toward positive.
    pub fn snap(self, spacing: i32) -> Result<Self> {
        self.validate()?;
        if !(1..=COORD_LIMIT).contains(&spacing) {
            return Err("D_POSITION invalid grid spacing".into());
        }
        let round = |v: i32| (v + spacing / 2).div_euclid(spacing) * spacing;
        let point = Self {
            x: round(self.x),
            y: round(self.y),
        };
        point.validate()?;
        Ok(point)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub name: String,
    pub kind: String,
    pub unit: String,
    pub args: Vec<String>,
    pub position: Position,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Connection {
    pub id: ConnectionId,
    pub from: PortId,
    pub to: PortId,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Event {
    node: NodeId,
    name: String,
    direction: String,
    threshold: String,
    reset: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DraftTarget {
    Time,
    Solver,
    Node(NodeId),
    Connection(ConnectionId),
    Event(NodeId),
}
#[derive(Debug, PartialEq)]
pub struct DraftDiagnostic {
    pub diagnostic: Diagnostic,
    pub target: Option<DraftTarget>,
    pub port: Option<PortId>,
    pub related_wires: Vec<ConnectionId>,
}
impl std::fmt::Display for DraftDiagnostic {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.diagnostic.detail)
    }
}
impl std::error::Error for DraftDiagnostic {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphDocument {
    nodes: BTreeMap<NodeId, Node>,
    connections: BTreeMap<ConnectionId, Connection>,
    events: BTreeMap<String, Event>,
    time: Option<(String, String)>,
    solver: Option<Vec<String>>,
    next_node: u32,
    next_connection: u32,
}
impl Default for GraphDocument {
    fn default() -> Self {
        Self {
            nodes: BTreeMap::new(),
            connections: BTreeMap::new(),
            events: BTreeMap::new(),
            time: None,
            solver: None,
            next_node: 1,
            next_connection: 1,
        }
    }
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 4096
        && !s
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '#')
}
fn parse_value<T: std::str::FromStr>(s: &str) -> Result<T> {
    s.parse()
        .map_err(|_| "D_SYNTAX invalid document integer".into())
}
fn fields_text(parts: &[String]) -> String {
    parts.join(" ")
}

impl GraphDocument {
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }
    pub fn connections(&self) -> impl Iterator<Item = &Connection> {
        self.connections.values()
    }

    /// Declared port counts for each stable node ID, independent of wiring.
    /// A locally invalid block has no counts. These are port counts, not
    /// vector widths, and do not prove that the graph is runnable.
    pub fn declared_port_counts(
        &self,
    ) -> impl Iterator<Item = (NodeId, Option<(usize, usize)>)> + '_ {
        self.nodes().map(|node| {
            let args: Vec<&str> = node.args.iter().map(String::as_str).collect();
            let counts =
                crate::graph::declared_port_counts(&node.name, &node.kind, &node.unit, &args).ok();
            (node.id, counts)
        })
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }
    pub fn time(&self) -> Option<(&str, &str)> {
        self.time.as_ref().map(|(a, b)| (a.as_str(), b.as_str()))
    }
    pub fn solver(&self) -> Option<&[String]> {
        self.solver.as_deref()
    }

    /// Import an executable graph; comments and spelling of endpoint .0
    /// are not preserved, but executable tokens and connections are.
    pub fn import_graph(text: &str) -> Result<Self> {
        Graph::parse(text)?;
        let source: Vec<Vec<_>> = text
            .trim_start_matches('\u{feff}')
            .lines()
            .map(|l| {
                l.split('#')
                    .next()
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect::<Vec<_>>()
            })
            .filter(|parts| !parts.is_empty())
            .skip(1)
            .collect();
        let mut doc = Self::default();
        let mut names = BTreeMap::new();
        for parts in &source {
            match parts.as_slice() {
                ["block", name, kind, unit, args @ ..] => {
                    let id = doc.new_node_id()?;
                    let slot = (id.0 - 1) as i32;
                    let position = Position {
                        x: (slot % 5) * 192,
                        y: (slot / 5) * 112,
                    };
                    doc.nodes.insert(
                        id,
                        Node {
                            id,
                            name: (*name).into(),
                            kind: (*kind).into(),
                            unit: (*unit).into(),
                            args: args.iter().map(|s| (*s).into()).collect(),
                            position,
                        },
                    );
                    names.insert(*name, id);
                }
                ["time", a, b] => doc.time = Some(((*a).into(), (*b).into())),
                ["solver", options @ ..] => {
                    doc.solver = Some(options.iter().map(|s| (*s).into()).collect())
                }
                _ => {}
            }
        }
        for parts in source {
            match parts.as_slice() {
                ["wire", from, to] => {
                    let endpoint = |s: &str, side| -> Result<PortId> {
                        let (name, port) = s.split_once('.').unwrap_or((s, "0"));
                        Ok(PortId {
                            node: *names.get(name).ok_or("D_WIRE unknown import node")?,
                            side,
                            index: parse_value(port)?,
                        })
                    };
                    let id = doc.new_connection_id()?;
                    doc.connections.insert(
                        id,
                        Connection {
                            id,
                            from: endpoint(from, PortSide::Output)?,
                            to: endpoint(to, PortSide::Input)?,
                        },
                    );
                }
                ["event", name, target, direction, threshold, reset] => {
                    let node = *names.get(target).ok_or("D_EVENT unknown import node")?;
                    let name = (*name).to_string();
                    doc.events.insert(
                        name.clone(),
                        Event {
                            node,
                            name,
                            direction: (*direction).into(),
                            threshold: (*threshold).into(),
                            reset: (*reset).into(),
                        },
                    );
                }
                _ => {}
            }
        }
        doc.validate_structure()?;
        Ok(doc)
    }

    fn new_node_id(&mut self) -> Result<NodeId> {
        let id = NodeId(self.next_node);
        self.next_node = self
            .next_node
            .checked_add(1)
            .ok_or("D_ID node IDs exhausted")?;
        Ok(id)
    }
    fn new_connection_id(&mut self) -> Result<ConnectionId> {
        let id = ConnectionId(self.next_connection);
        self.next_connection = self
            .next_connection
            .checked_add(1)
            .ok_or("D_ID connection IDs exhausted")?;
        Ok(id)
    }

    pub fn encode(&self) -> String {
        let mut out = format!(
            "ruat-graph-document 1\nnext {} {}\n",
            self.next_node, self.next_connection
        );
        if let Some((dt, end)) = &self.time {
            let _ = writeln!(out, "time {dt} {end}");
        }
        if let Some(options) = &self.solver {
            let _ = writeln!(out, "solver {}", fields_text(options));
        }
        for n in self.nodes.values() {
            let _ = write!(
                out,
                "node {} {} {} {} {} {}",
                n.id.0, n.position.x, n.position.y, n.name, n.kind, n.unit
            );
            for arg in &n.args {
                let _ = write!(out, " {arg}");
            }
            out.push('\n');
        }
        for c in self.connections.values() {
            let _ = writeln!(
                out,
                "connection {} {} {} {} {}",
                c.id.0, c.from.node.0, c.from.index, c.to.node.0, c.to.index
            );
        }
        for e in self.events.values() {
            let _ = writeln!(
                out,
                "event {} {} {} {} {}",
                e.node.0, e.name, e.direction, e.threshold, e.reset
            );
        }
        out
    }

    /// Read the editable version, including drafts that cannot yet execute.
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > DOCUMENT_LIMIT {
            return Err("D_LIMIT document too large".into());
        }
        let mut lines = text
            .trim_start_matches('\u{feff}')
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty());
        if lines.next().map(|(_, l)| l.trim()) != Some("ruat-graph-document 1") {
            return Err("D_VERSION expected ruat-graph-document 1".into());
        }
        let mut doc = Self::default();
        let mut saw_next = false;
        for (line, raw) in lines {
            let result = (|| -> Result<()> {
                if raw.len() > 8192 {
                    return Err("D_LIMIT document line too long".into());
                }
                let parts: Vec<_> = raw.split_whitespace().collect();
                let owned = |source: &[&str]| source.iter().map(|s| (*s).to_string()).collect();
                match parts.as_slice() {
                    ["next", node, connection] if !saw_next => {
                        doc.next_node = parse_value(node)?;
                        doc.next_connection = parse_value(connection)?;
                        saw_next = true;
                    }
                    ["time", a, b] if doc.time.is_none() => {
                        doc.time = Some(((*a).into(), (*b).into()));
                    }
                    ["solver", rest @ ..] if doc.solver.is_none() => {
                        doc.solver = Some(owned(rest));
                    }
                    ["node", id, x, y, name, kind, unit, args @ ..]
                        if doc.nodes.len() < NODE_LIMIT =>
                    {
                        let id = NodeId(parse_value(id)?);
                        let position = Position {
                            x: parse_value(x)?,
                            y: parse_value(y)?,
                        };
                        if doc
                            .nodes
                            .insert(
                                id,
                                Node {
                                    id,
                                    name: (*name).into(),
                                    kind: (*kind).into(),
                                    unit: (*unit).into(),
                                    args: owned(args),
                                    position,
                                },
                            )
                            .is_some()
                        {
                            return Err("D_ID duplicate node ID".into());
                        }
                    }
                    ["connection", id, a, p, b, q] if doc.connections.len() < WIRE_LIMIT => {
                        let id = ConnectionId(parse_value(id)?);
                        let from = PortId::output(NodeId(parse_value(a)?), parse_value(p)?);
                        let to = PortId::input(NodeId(parse_value(b)?), parse_value(q)?);
                        if doc
                            .connections
                            .insert(id, Connection { id, from, to })
                            .is_some()
                        {
                            return Err("D_ID duplicate connection ID".into());
                        }
                    }
                    ["event", node, name, direction, threshold, reset] if doc.events.len() < 64 => {
                        let name = (*name).to_string();
                        if doc
                            .events
                            .insert(
                                name.clone(),
                                Event {
                                    node: NodeId(parse_value(node)?),
                                    name,
                                    direction: (*direction).into(),
                                    threshold: (*threshold).into(),
                                    reset: (*reset).into(),
                                },
                            )
                            .is_some()
                        {
                            return Err("D_ID duplicate event name".into());
                        }
                    }
                    _ => {
                        return Err(
                            "D_SYNTAX invalid, repeated or oversized document record".into()
                        );
                    }
                }
                Ok(())
            })();
            result.map_err(|e| format!("line {}: {e}", line + 1))?;
        }
        if !saw_next {
            return Err("D_ID missing ID counters".into());
        }
        doc.validate_structure()?;
        Ok(doc)
    }

    fn validate_structure(&self) -> Result<()> {
        if self.nodes.len() > NODE_LIMIT
            || self.connections.len() > WIRE_LIMIT
            || self.events.len() > 64
        {
            return Err("D_LIMIT document item limit".into());
        }
        let mut names = BTreeSet::new();
        if self.next_node == 0 || self.next_connection == 0 {
            return Err("D_ID invalid zero counter".into());
        }
        for n in self.nodes.values() {
            n.position.validate()?;
            if n.id.0 == 0
                || n.id.0 >= self.next_node
                || !identifier(&n.name)
                || !names.insert(n.name.as_str())
            {
                return Err("D_ID duplicate name or invalid stable node identity".into());
            }
            if !token(&n.kind) || !token(&n.unit) || n.args.iter().any(|s| !token(s)) {
                return Err("D_TOKEN invalid node token".into());
            }
        }
        for c in self.connections.values() {
            if c.id.0 == 0
                || c.id.0 >= self.next_connection
                || c.from.side != PortSide::Output
                || c.to.side != PortSide::Input
                || !self.nodes.contains_key(&c.from.node)
                || !self.nodes.contains_key(&c.to.node)
            {
                return Err("D_WIRE invalid connection identity, node or direction".into());
            }
        }
        for e in self.events.values() {
            if !identifier(&e.name)
                || !self.nodes.contains_key(&e.node)
                || !token(&e.direction)
                || !token(&e.threshold)
                || !token(&e.reset)
            {
                return Err("D_EVENT invalid event identity or tokens".into());
            }
        }
        if self
            .time
            .as_ref()
            .is_some_and(|(a, b)| !token(a) || !token(b))
            || self
                .solver
                .as_ref()
                .is_some_and(|v| v.iter().any(|s| !token(s)))
        {
            return Err("D_TOKEN invalid setting token".into());
        }
        let encoded = self.encode();
        // Reserve growth of both persisted u32 counters. Undo restores content
        // but not counters; even a near-capacity prior snapshot must stay writable.
        let counter_headroom =
            20 - self.next_node.to_string().len() - self.next_connection.to_string().len();
        if encoded.len() + counter_headroom > DOCUMENT_LIMIT
            || encoded.lines().any(|l| l.len() > 8192)
        {
            return Err("D_LIMIT encoded document too large".into());
        }
        Ok(())
    }

    fn graph_source(&self) -> (String, Vec<Option<DraftTarget>>) {
        let mut out = String::from("ruat-graph 1\n");
        let mut locations = vec![None];
        if let Some((dt, end)) = &self.time {
            let _ = writeln!(out, "time {dt} {end}");
            locations.push(Some(DraftTarget::Time));
        }
        if let Some(s) = &self.solver {
            let _ = writeln!(out, "solver {}", fields_text(s));
            locations.push(Some(DraftTarget::Solver));
        }
        for n in self.nodes.values() {
            let _ = write!(out, "block {} {} {}", n.name, n.kind, n.unit);
            for arg in &n.args {
                let _ = write!(out, " {arg}");
            }
            out.push('\n');
            locations.push(Some(DraftTarget::Node(n.id)));
        }
        for c in self.connections.values() {
            let _ = writeln!(
                out,
                "wire {}.{} {}.{}",
                self.nodes[&c.from.node].name,
                c.from.index,
                self.nodes[&c.to.node].name,
                c.to.index
            );
            locations.push(Some(DraftTarget::Connection(c.id)));
        }
        for e in self.events.values() {
            let _ = writeln!(
                out,
                "event {} {} {} {} {}",
                e.name, self.nodes[&e.node].name, e.direction, e.threshold, e.reset
            );
            locations.push(Some(DraftTarget::Event(e.node)));
        }
        (out, locations)
    }

    fn checked_source(&self) -> std::result::Result<(String, Graph), DraftDiagnostic> {
        let (source, locations) = self.graph_source();
        let graph = Graph::checked(&source).map_err(|diagnostic| {
            let detail = &diagnostic.detail;
            let mut target = diagnostic
                .line
                .and_then(|line| line.checked_sub(1))
                .and_then(|i| locations.get(i).copied().flatten());
            let mut port = None;
            let mut related_wires = Vec::new();
            if let Some(DraftTarget::Connection(id)) = target {
                let wire = self.connections[&id];
                related_wires.push(id);
                let reason = detail.split_once(": ").map_or("", |(_, reason)| reason);
                if reason.starts_with("G_PORT invalid output") {
                    port = Some(wire.from);
                } else if reason.starts_with("G_PORT invalid input")
                    || reason.starts_with("G_TYPE ")
                    || reason.starts_with("G_DRIVER ")
                {
                    port = Some(wire.to);
                    if reason.starts_with("G_DRIVER ") {
                        related_wires.extend(
                            self.connections
                                .values()
                                .filter(|candidate| candidate.id != id && candidate.to == wire.to)
                                .map(|candidate| candidate.id),
                        );
                    }
                }
            } else if let Some(endpoint) = detail.strip_prefix("G_MISSING unconnected input ") {
                port = self.port_named(endpoint, PortSide::Input);
                target = port.map(|p| DraftTarget::Node(p.node));
            } else if let Some(edges) = detail.strip_prefix("G_LOOP algebraic loop: ") {
                for edge in edges.split(", ") {
                    if let Some((from, to)) = edge.split_once(" -> ")
                        && let (Some(from), Some(to)) = (
                            self.port_named(from, PortSide::Output),
                            self.port_named(to, PortSide::Input),
                        )
                        && let Some(wire) = self
                            .connections
                            .values()
                            .find(|candidate| candidate.from == from && candidate.to == to)
                    {
                        related_wires.push(wire.id);
                    }
                }
                target = related_wires.first().copied().map(DraftTarget::Connection);
            } else if detail.starts_with("G_TIME ") {
                target = Some(DraftTarget::Time);
            } else if detail.starts_with("G_SOLVER ") {
                target = Some(DraftTarget::Solver);
            }
            DraftDiagnostic {
                diagnostic,
                target,
                port,
                related_wires,
            }
        })?;
        Ok((source, graph))
    }

    // Presentation-only decoration of the compiler's existing diagnostic.
    // No port, unit or wiring rules are duplicated in the draft format.
    fn port_named(&self, endpoint: &str, side: PortSide) -> Option<PortId> {
        let (name, index) = endpoint.split_once('.')?;
        let node = self.nodes.values().find(|node| node.name == name)?.id;
        Some(PortId {
            node,
            side,
            index: index.parse().ok()?,
        })
    }

    pub fn compile(&self) -> std::result::Result<Graph, DraftDiagnostic> {
        self.checked_source().map(|(_, graph)| graph)
    }
    pub fn export_graph(&self) -> std::result::Result<String, DraftDiagnostic> {
        self.checked_source().map(|(source, _)| source)
    }
}

#[derive(Clone, Debug)]
pub enum Edit {
    AddNode {
        name: String,
        kind: String,
        unit: String,
        args: Vec<String>,
        position: Position,
    },
    RenameNode {
        id: NodeId,
        name: String,
    },
    MoveNode {
        id: NodeId,
        position: Position,
    },
    ConfigureNode {
        id: NodeId,
        unit: String,
        args: Vec<String>,
    },
    RemoveNode {
        id: NodeId,
    },
    Connect {
        from: PortId,
        to: PortId,
    },
    Disconnect {
        id: ConnectionId,
    },
    SetTime(Option<(String, String)>),
    SetSolver(Option<Vec<String>>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditOutcome {
    None,
    Node(NodeId),
    Connection(ConnectionId),
}

/// A successful change counts as one undo transaction. History is bounded and
/// deliberately not serialized; identity counters never go backward.
pub struct Editor {
    document: GraphDocument,
    undo: VecDeque<GraphDocument>,
    redo: VecDeque<GraphDocument>,
}
impl Editor {
    pub fn new(document: GraphDocument) -> Self {
        Self {
            document,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
        }
    }

    pub fn document(&self) -> &GraphDocument {
        &self.document
    }
    pub fn into_document(self) -> GraphDocument {
        self.document
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn apply(&mut self, edit: Edit) -> Result<EditOutcome> {
        let mut draft = self.document.clone();
        let outcome = match edit {
            Edit::AddNode {
                name,
                kind,
                unit,
                args,
                position,
            } => {
                let id = draft.new_node_id()?;
                draft.nodes.insert(
                    id,
                    Node {
                        id,
                        name,
                        kind,
                        unit,
                        args,
                        position,
                    },
                );
                EditOutcome::Node(id)
            }
            Edit::RenameNode { id, name } => {
                draft
                    .nodes
                    .get_mut(&id)
                    .ok_or("D_ID unknown edit node")?
                    .name = name;
                EditOutcome::None
            }
            Edit::MoveNode { id, position } => {
                draft
                    .nodes
                    .get_mut(&id)
                    .ok_or("D_ID unknown edit node")?
                    .position = position;
                EditOutcome::None
            }
            Edit::ConfigureNode { id, unit, args } => {
                let n = draft.nodes.get_mut(&id).ok_or("D_ID unknown edit node")?;
                n.unit = unit;
                n.args = args;
                EditOutcome::None
            }
            Edit::RemoveNode { id } => {
                if draft.nodes.remove(&id).is_none() {
                    return Err("D_ID unknown edit node".into());
                }
                draft
                    .connections
                    .retain(|_, w| w.from.node != id && w.to.node != id);
                draft.events.retain(|_, e| e.node != id);
                EditOutcome::None
            }
            Edit::Connect { from, to } => {
                let id = draft.new_connection_id()?;
                draft.connections.insert(id, Connection { id, from, to });
                EditOutcome::Connection(id)
            }
            Edit::Disconnect { id } => {
                if draft.connections.remove(&id).is_none() {
                    return Err("D_ID unknown edit connection".into());
                }
                EditOutcome::None
            }
            Edit::SetTime(time) => {
                draft.time = time;
                EditOutcome::None
            }
            Edit::SetSolver(solver) => {
                draft.solver = solver;
                EditOutcome::None
            }
        };
        self.commit(draft)?;
        Ok(outcome)
    }

    fn commit(&mut self, draft: GraphDocument) -> Result<()> {
        draft.validate_structure()?;
        if draft != self.document {
            self.undo
                .push_back(std::mem::replace(&mut self.document, draft));
            if self.undo.len() > HISTORY_LIMIT {
                self.undo.pop_front();
            }
            self.redo.clear();
        }
        Ok(())
    }

    fn restore(&mut self, mut snapshot: GraphDocument) -> GraphDocument {
        snapshot.next_node = snapshot.next_node.max(self.document.next_node);
        snapshot.next_connection = snapshot.next_connection.max(self.document.next_connection);
        std::mem::replace(&mut self.document, snapshot)
    }

    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop_back() else {
            return false;
        };
        let old = self.restore(snapshot);
        self.redo.push_back(old);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop_back() else {
            return false;
        };
        let old = self.restore(snapshot);
        self.undo.push_back(old);
        true
    }
}
