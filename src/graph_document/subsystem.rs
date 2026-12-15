//! Isolated one-layer subsystem probe. This is not a project file format.
//! Definitions own primitive drafts. Expansion aliases ports without adding
//! blocks, clocks, or arithmetic. Only the ordinary Graph compiler can run it.

use super::{
    Connection, ConnectionId, DraftTarget, GraphDocument, NODE_LIMIT, Node, NodeId, PortId,
    PortSide, WIRE_LIMIT,
};
use crate::{
    Result,
    graph::{GRAPH_LIMIT, Graph, Port, declared_port},
};
use std::collections::{BTreeMap, BTreeSet};

pub mod authoring;
#[doc(hidden)]
pub mod codec;

const DEFINITION_LIMIT: usize = 32;
const INSTANCE_LIMIT: usize = 64;
const BORDER_LIMIT: usize = 32;
const RESERVED: &str = "rh_";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct DefinitionId(pub u32);
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct InstanceId(pub u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Alias {
    pub local: PortId,
    pub port_type: Port,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Definition {
    pub document: GraphDocument,
    pub inputs: BTreeMap<u16, Alias>,
    pub outputs: BTreeMap<u16, Alias>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Endpoint {
    Root(PortId),
    Instance { instance: InstanceId, port: u16 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundaryWire {
    pub from: Endpoint,
    pub to: Endpoint,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum NodeOrigin {
    Root(NodeId),
    Local(InstanceId, NodeId),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireOrigin {
    Root(ConnectionId),
    Local(InstanceId, ConnectionId),
    Boundary(ConnectionId),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SubsystemDraft {
    pub root: GraphDocument,
    pub definitions: BTreeMap<DefinitionId, Definition>,
    pub instances: BTreeMap<InstanceId, DefinitionId>,
    pub boundary: BTreeMap<ConnectionId, BoundaryWire>,
}

#[derive(Debug)]
pub struct Flattened {
    pub graph: Graph,
    pub source: String,
    /// Keys are authored identities, never layout positions or display labels.
    pub node_names: BTreeMap<NodeOrigin, String>,
    /// The strict flat-document wire IDs used for compiler diagnostic mapping.
    pub wire_origins: BTreeMap<ConnectionId, WireOrigin>,
}

impl SubsystemDraft {
    /// Construct a transient primitive graph, never mutating any source draft.
    /// All templates must be used and have a nonempty typed input/output border.
    /// Root time and solver are global. There are no per-instance overrides,
    /// nested instances, or events in this prototype.
    pub fn flatten(&self) -> Result<Flattened> {
        self.preflight()?;
        let mut flat = FlatBuilder::new(&self.root)?;
        for node in self.root.nodes() {
            flat.add_node(NodeOrigin::Root(node.id), node, node.name.clone())?;
        }
        for (&instance, &key) in &self.instances {
            for node in self.definitions[&key].document.nodes() {
                let name = format!("{RESERVED}{:08x}_{:08x}", instance.0, node.id.0);
                flat.add_node(NodeOrigin::Local(instance, node.id), node, name)?;
            }
        }
        for wire in self.root.connections() {
            flat.add_wire(wire.from, wire.to, None, None, WireOrigin::Root(wire.id))?;
        }
        for (&instance, &key) in &self.instances {
            for wire in self.definitions[&key].document.connections() {
                flat.add_wire(
                    wire.from,
                    wire.to,
                    Some(instance),
                    Some(instance),
                    WireOrigin::Local(instance, wire.id),
                )?;
            }
        }
        for (&wire_id, wire) in &self.boundary {
            let (from_scope, from) = self.resolve(wire.from, PortSide::Output)?;
            let (to_scope, to) = self.resolve(wire.to, PortSide::Input)?;
            flat.add_wire(
                from,
                to,
                from_scope,
                to_scope,
                WireOrigin::Boundary(wire_id),
            )?;
        }
        flat.finish()
    }

    fn preflight(&self) -> Result<()> {
        let root = &self.root;
        if self.definitions.len() > DEFINITION_LIMIT
            || self.instances.len() > INSTANCE_LIMIT
            || self.boundary.len() > WIRE_LIMIT
        {
            return Err("H_LIMIT too many definitions, instances or boundary wires".into());
        }
        if self.instances.is_empty() {
            return Err("H_INSTANCE expected at least one subsystem instance".into());
        }
        if !root.events.is_empty() {
            return Err("H_EVENT events are unsupported by this subsystem probe".into());
        }
        if root.nodes().any(|n| n.name.starts_with(RESERVED)) {
            return Err("H_ID reserved expanded-node namespace".into());
        }

        let mut nodes = root.nodes.len();
        let mut wires = root.connections.len() + self.boundary.len();
        let mut used = BTreeSet::new();
        for (&instance, &key) in &self.instances {
            if instance.0 == 0 || key.0 == 0 {
                return Err("H_ID zero instance or definition ID".into());
            }
            let definition = self
                .definitions
                .get(&key)
                .ok_or("H_INSTANCE unknown definition")?;
            used.insert(key);
            nodes += definition.document.nodes.len();
            wires += definition.document.connections.len();
            if nodes > NODE_LIMIT || wires > WIRE_LIMIT {
                return Err("H_LIMIT expanded node or wire limit".into());
            }
        }
        if used.len() != self.definitions.len() {
            return Err("H_INSTANCE unused definition in this probe".into());
        }
        for (id, definition) in &self.definitions {
            definition
                .validate_border()
                .map_err(|e| format!("definition {}: {e}", id.0))?;
        }

        let mut driven = BTreeSet::new();
        for (id, wire) in &self.boundary {
            if id.0 == 0 {
                return Err("H_ID zero boundary wire ID".into());
            }
            let (from_scope, _) = self.resolve(wire.from, PortSide::Output)?;
            let (to_scope, _) = self.resolve(wire.to, PortSide::Input)?;
            if from_scope == to_scope {
                return Err("H_CUT same-owner wire must be authored inside that owner".into());
            }
            if let Some(instance) = to_scope
                && let Endpoint::Instance { port, .. } = wire.to
                && !driven.insert((instance, port))
            {
                return Err(format!(
                    "H_DRIVER instance {} inlet {port} has more than one boundary driver",
                    instance.0
                ));
            }
        }
        for (&instance, &key) in &self.instances {
            for &inlet in self.definitions[&key].inputs.keys() {
                if !driven.contains(&(instance, inlet)) {
                    return Err(format!(
                        "H_CUT instance {} inlet {inlet} not driven",
                        instance.0
                    ));
                }
            }
        }
        Ok(())
    }

    fn resolve(&self, endpoint: Endpoint, side: PortSide) -> Result<(Option<InstanceId>, PortId)> {
        match endpoint {
            Endpoint::Root(port) => {
                if port.side != side || !self.root.nodes.contains_key(&port.node) {
                    return Err(
                        "H_CUT root endpoint has wrong direction or is not root-owned".into(),
                    );
                }
                Ok((None, port))
            }
            Endpoint::Instance { instance, port } => {
                let key = self
                    .instances
                    .get(&instance)
                    .ok_or("H_CUT unknown instance")?;
                let d = self
                    .definitions
                    .get(key)
                    .ok_or("H_CUT unknown definition")?;
                let aliases = match side {
                    PortSide::Input => &d.inputs,
                    PortSide::Output => &d.outputs,
                };
                let alias = aliases
                    .get(&port)
                    .ok_or("H_CUT unknown directional border port")?;
                Ok((Some(instance), alias.local))
            }
        }
    }
}

impl Definition {
    fn validate_border(&self) -> Result<()> {
        if self.document.time.is_some() || self.document.solver.is_some() {
            return Err("H_CLOCK definition may not set its own time or solver".into());
        }
        if !self.document.events.is_empty() {
            return Err("H_EVENT definition events are unsupported".into());
        }
        if self.inputs.is_empty()
            || self.outputs.is_empty()
            || self.inputs.len() > BORDER_LIMIT
            || self.outputs.len() > BORDER_LIMIT
        {
            return Err("H_BORDER expected 1..32 typed inputs and outputs".into());
        }

        let locally_driven: BTreeSet<_> = self
            .document
            .connections()
            .map(|wire| (wire.to.node, wire.to.index))
            .collect();
        for (direction, aliases) in [
            (PortSide::Input, &self.inputs),
            (PortSide::Output, &self.outputs),
        ] {
            let mut mapped = BTreeSet::new();
            for (&key, alias) in aliases {
                let port = alias.local;
                if port.side != direction || !mapped.insert((port.node, port.index)) {
                    return Err(format!("H_BORDER wrong-side or repeated local alias {key}"));
                }
                if direction == PortSide::Input && locally_driven.contains(&(port.node, port.index))
                {
                    return Err(format!("H_DRIVER inlet {key} also has an internal driver"));
                }
                let node = self
                    .document
                    .node(port.node)
                    .ok_or("H_BORDER unknown local node")?;
                let args: Vec<_> = node.args.iter().map(String::as_str).collect();
                let actual = declared_port(
                    &node.name,
                    &node.kind,
                    &node.unit,
                    &args,
                    direction == PortSide::Output,
                    usize::from(port.index),
                )
                .map_err(|e| format!("H_BORDER invalid primitive port {key}: {e}"))?;
                if alias.port_type != actual {
                    return Err(format!(
                        "H_TYPE declared border port {key} differs from {actual:?}"
                    ));
                }
            }
        }
        Ok(())
    }
}

struct FlatBuilder {
    document: GraphDocument,
    node_ids: BTreeMap<NodeOrigin, NodeId>,
    node_origins: BTreeMap<NodeId, NodeOrigin>,
    wire_origins: BTreeMap<ConnectionId, WireOrigin>,
    bytes: usize,
}
impl FlatBuilder {
    fn new(root: &GraphDocument) -> Result<Self> {
        let time = root.time.clone();
        let solver = root.solver.clone();
        let mut bytes = "ruat-graph 1\n".len();
        if let Some((step, end)) = &time {
            bytes += "time  \n".len() + step.len() + end.len();
        }
        if let Some(options) = &solver {
            bytes += "solver \n".len() + super::fields_text(options).len();
        }
        if bytes > GRAPH_LIMIT {
            return Err("H_LIMIT expanded graph byte limit".into());
        }
        Ok(Self {
            document: GraphDocument {
                time,
                solver,
                ..GraphDocument::default()
            },
            node_ids: BTreeMap::new(),
            node_origins: BTreeMap::new(),
            wire_origins: BTreeMap::new(),
            bytes,
        })
    }

    fn reserve_line(&mut self, len: usize) -> Result<()> {
        // Each term is already bounded by GraphDocument (and generated names
        // are <= 20 bytes); stop accumulating before cloning another line.
        self.bytes += len;
        if self.bytes > GRAPH_LIMIT {
            return Err("H_LIMIT expanded graph byte limit".into());
        }
        Ok(())
    }

    fn add_node(&mut self, origin: NodeOrigin, node: &Node, name: String) -> Result<()> {
        self.reserve_line(
            "block   \n".len()
                + name.len()
                + node.kind.len()
                + node.unit.len()
                + node.args.iter().map(|a| 1 + a.len()).sum::<usize>(),
        )?;
        let id = self.document.new_node_id()?;
        self.document.nodes.insert(
            id,
            Node {
                id,
                name,
                kind: node.kind.clone(),
                unit: node.unit.clone(),
                args: node.args.clone(),
                position: node.position,
            },
        );
        self.node_ids.insert(origin, id);
        self.node_origins.insert(id, origin);
        Ok(())
    }

    fn add_wire(
        &mut self,
        from: PortId,
        to: PortId,
        from_scope: Option<InstanceId>,
        to_scope: Option<InstanceId>,
        origin: WireOrigin,
    ) -> Result<()> {
        let translate = |port: PortId, owner| {
            let origin = match owner {
                Some(instance) => NodeOrigin::Local(instance, port.node),
                None => NodeOrigin::Root(port.node),
            };
            let id = self
                .node_ids
                .get(&origin)
                .ok_or("H_CUT unknown owner node")?;
            Ok::<_, String>(PortId { node: *id, ..port })
        };
        let from = translate(from, from_scope)?;
        let to = translate(to, to_scope)?;
        self.reserve_line(
            "wire . .\n".len()
                + self.document.nodes[&from.node].name.len()
                + self.document.nodes[&to.node].name.len()
                + from.index.to_string().len()
                + to.index.to_string().len(),
        )?;
        let id = self.document.new_connection_id()?;
        self.document
            .connections
            .insert(id, Connection { id, from, to });
        self.wire_origins.insert(id, origin);
        Ok(())
    }

    fn finish(self) -> Result<Flattened> {
        let (source, graph) = self.document.checked_source().map_err(|issue| {
            let origin = match issue.target {
                Some(DraftTarget::Node(id)) => format!("{:?}: ", self.node_origins[&id]),
                Some(DraftTarget::Connection(id)) => format!("{:?}: ", self.wire_origins[&id]),
                _ => String::new(),
            };
            format!("H_GRAPH {origin}{}", issue.diagnostic.detail)
        })?;
        debug_assert_eq!(self.bytes, source.len());
        let node_names = self
            .node_ids
            .into_iter()
            .map(|(origin, id)| (origin, self.document.nodes[&id].name.clone()))
            .collect();
        Ok(Flattened {
            graph,
            source,
            node_names,
            wire_origins: self.wire_origins,
        })
    }
}
