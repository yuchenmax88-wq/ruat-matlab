//! Pure one-layer authoring transactions: a checked extraction or placement
//! proposal, returning one CanvasV2. The native worker owns the sole accepted
//! editor and the session cursor/history; this module performs no I/O.

use crate::{
    Result,
    graph::{Graph, Port},
    graph_document::{
        Connection, ConnectionId, Edit, Editor, GraphDocument, NodeId, PortId, PortSide, Position,
        subsystem::{
            Alias, BoundaryWire, Definition, DefinitionId, Endpoint, InstanceId, NodeOrigin,
            SubsystemDraft,
            codec::{CanvasV2, DocumentGuid},
        },
    },
};
use std::collections::{BTreeMap, BTreeSet};

const GROUP_NODES: usize = 32;
const ROOT_NODES: usize = 128;
const CROSSINGS: usize = 64;

#[derive(Clone, Copy)]
pub struct TypedAlias {
    pub id: u16,
    pub local: PortId,
    pub port_type: Port,
}

pub struct Group<'a> {
    pub expected_revision: u32,
    pub guid: DocumentGuid,
    pub instance: InstanceId,
    pub definition: DefinitionId,
    pub position: Position,
    pub nodes: &'a [NodeId],
    /// The caller must preview *all* crossing wires, including every fanout.
    pub cut: &'a [Connection],
    pub inputs: &'a [TypedAlias],
    pub outputs: &'a [TypedAlias],
}

fn actual_port<'a>(graph: &'a Graph, name: &str, port: PortId) -> Result<&'a Port> {
    let description = graph
        .blocks()
        .find(|block| block.id == name)
        .ok_or("H2_EDIT_OWNER unknown compiled node")?;
    let types = match port.side {
        PortSide::Input => &description.inputs,
        PortSide::Output => &description.outputs,
    };
    types
        .get(usize::from(port.index))
        .ok_or_else(|| "H2_EDIT_TYPE unknown typed port slot".into())
}

fn alias_map(
    flat: &GraphDocument,
    graph: &Graph,
    selected: &BTreeSet<NodeId>,
    side: PortSide,
    items: &[TypedAlias],
) -> Result<BTreeMap<u16, Alias>> {
    if !(1..=32).contains(&items.len()) {
        return Err("H2_EDIT_ALIAS expected 1..32 input and output aliases".into());
    }
    let mut aliases = BTreeMap::new();
    let mut local = BTreeSet::new();
    for &TypedAlias {
        id,
        local: port,
        port_type,
    } in items
    {
        if port.side != side
            || !selected.contains(&port.node)
            || !local.insert((port.node, port.index))
        {
            return Err("H2_EDIT_ALIAS wrong owner, direction or repeated local cut".into());
        }
        let node = flat
            .node(port.node)
            .ok_or("H2_EDIT_OWNER missing selected primitive")?;
        if *actual_port(graph, &node.name, port)? != port_type {
            return Err("H2_EDIT_TYPE typed alias differs from real compiler port".into());
        }
        if aliases
            .insert(
                id,
                Alias {
                    local: port,
                    port_type,
                },
            )
            .is_some()
        {
            return Err("H2_EDIT_ALIAS duplicate alias ID".into());
        }
    }
    Ok(aliases)
}

fn alias_for(aliases: &BTreeMap<u16, Alias>, port: PortId) -> Result<u16> {
    aliases
        .iter()
        .find_map(|(&key, a)| (a.local == port).then_some(key))
        .ok_or_else(|| "H2_EDIT_ALIAS no exact alias for crossing endpoint".into())
}

/// Pure Group preview. A caller must not switch the accepted flat document
/// into a different format until this returns success and the user confirms
/// the intended group. This prototype supplies no auto-conversion path.
pub fn extract(flat: &GraphDocument, revision: u32, group: &Group<'_>) -> Result<CanvasV2> {
    if revision == 0 || group.expected_revision != revision {
        return Err("H2_EDIT_REVISION stale flat revision".into());
    }
    if revision == u32::MAX {
        return Err("H2_EDIT_COUNTER revision exhausted".into());
    }
    let selected: BTreeSet<_> = group.nodes.iter().copied().collect();
    if selected.len() != group.nodes.len()
        || !(1..=GROUP_NODES).contains(&selected.len())
        || selected.len() >= flat.nodes().count()
        || flat.nodes().count() > ROOT_NODES
        || selected.iter().any(|&id| flat.node(id).is_none())
        || group.instance.0 == 0
        || group.definition.0 == 0
    {
        return Err("H2_EDIT_OWNER selection, ownership or stable identity out of bounds".into());
    }
    // Existing v1 writer supplies the event record; the test helper has no
    // privileged graph-document internals and does not parse a second grammar.
    if flat.encode().lines().any(|line| line.starts_with("event ")) {
        return Err("H2_EDIT_EVENT event-bearing groups are unsupported".into());
    }

    let cut: BTreeMap<_, _> = flat
        .connections()
        .filter(|w| selected.contains(&w.from.node) != selected.contains(&w.to.node))
        .map(|w| (w.id, *w))
        .collect();
    let supplied: BTreeMap<_, _> = group.cut.iter().map(|w| (w.id, *w)).collect();
    if cut.is_empty()
        || cut.len() > CROSSINGS
        || supplied.len() != group.cut.len()
        || supplied != cut
    {
        return Err("H2_EDIT_CUT incomplete, duplicate or stale crossing witness".into());
    }
    let graph = flat.compile().map_err(|issue| issue.to_string())?;
    let inputs = alias_map(flat, &graph, &selected, PortSide::Input, group.inputs)?;
    let outputs = alias_map(flat, &graph, &selected, PortSide::Output, group.outputs)?;
    let mut used_in = BTreeSet::new();
    let mut used_out = BTreeSet::new();
    let mut boundary = BTreeMap::new();
    let instance = group.instance;
    for (id, wire) in cut {
        let (from, to) = if selected.contains(&wire.from.node) {
            let port = alias_for(&outputs, wire.from)?;
            used_out.insert(port);
            (
                Endpoint::Instance { instance, port },
                Endpoint::Root(wire.to),
            )
        } else {
            let port = alias_for(&inputs, wire.to)?;
            used_in.insert(port);
            (
                Endpoint::Root(wire.from),
                Endpoint::Instance { instance, port },
            )
        };
        boundary.insert(id, BoundaryWire { from, to });
    }
    if !inputs.keys().copied().eq(used_in) || !outputs.keys().copied().eq(used_out) {
        return Err("H2_EDIT_CUT an alias is not an actual crossing".into());
    }
    let mut root = Editor::new(flat.clone());
    let mut local = Editor::new(flat.clone());
    for node in flat.nodes() {
        if selected.contains(&node.id) {
            root.apply(Edit::RemoveNode { id: node.id })?;
        } else {
            local.apply(Edit::RemoveNode { id: node.id })?;
        }
    }
    // One root clock and solver, also for formerly continuous/discrete local blocks.
    local.apply(Edit::SetTime(None))?;
    local.apply(Edit::SetSolver(None))?;
    let candidate = CanvasV2 {
        guid: group.guid,
        draft: SubsystemDraft {
            root: root.into_document(),
            definitions: BTreeMap::from([(
                group.definition,
                Definition {
                    document: local.into_document(),
                    inputs,
                    outputs,
                },
            )]),
            instances: BTreeMap::from([(instance, group.definition)]),
            boundary,
        },
        instance_positions: BTreeMap::from([(instance, group.position)]),
    };
    candidate.encode()?;
    Ok(candidate)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    pub revision: u32,
    pub guid: DocumentGuid,
    pub next_instance: InstanceId,
    pub first_boundary: ConnectionId,
}

#[derive(Clone, Copy)]
pub struct Feed {
    pub alias: u16,
    pub from_root: PortId,
}

#[derive(Clone, Copy)]
pub struct Receive {
    pub alias: u16,
    /// The selected old root-to-root edge *and* its exact ports. Do not use
    /// H1's display wire number or guess which old driver to remove.
    pub replace: Connection,
}

pub struct Place<'a> {
    pub ticket: Ticket,
    pub definition: DefinitionId,
    pub position: Position,
    pub feeds: &'a [Feed],
    pub receivers: &'a [Receive],
}

/// A single accepted structural graph plus an append-only authoring revision.
/// Removal/undo/reuse of hierarchy IDs across reopen is outside this helper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlacementSession {
    accepted: CanvasV2,
    ticket: Ticket,
}

impl PlacementSession {
    pub fn new(accepted: CanvasV2, revision: u32) -> Result<Self> {
        accepted.encode()?;
        let last_instance = accepted
            .draft
            .instances
            .keys()
            .next_back()
            .map_or(0, |id| id.0);
        let root_wires = accepted.draft.root.connections().map(|wire| wire.id.0);
        let cut_wires = accepted.draft.boundary.keys().map(|id| id.0);
        let last_wire = root_wires.chain(cut_wires).max().unwrap_or(0);
        let ticket = Ticket {
            revision,
            guid: accepted.guid,
            next_instance: InstanceId(
                last_instance
                    .checked_add(1)
                    .ok_or("H2_EDIT_COUNTER instance IDs exhausted")?,
            ),
            first_boundary: ConnectionId(
                last_wire
                    .checked_add(1)
                    .ok_or("H2_EDIT_COUNTER wire IDs exhausted")?,
            ),
        };
        if revision == 0 {
            return Err("H2_EDIT_REVISION missing accepted revision".into());
        }
        Ok(Self { accepted, ticket })
    }

    /// Retain epoch-local allocation high water when verifying another
    /// proposal after Undo. Reopen derives a new epoch from the saved graph.
    /// Existing owner IDs cannot be undercut by the supplied minima.
    pub fn with_minimum_cursors(
        mut self,
        minimum_instance: InstanceId,
        minimum_boundary: ConnectionId,
    ) -> Self {
        self.ticket.next_instance = self.ticket.next_instance.max(minimum_instance);
        self.ticket.first_boundary = self.ticket.first_boundary.max(minimum_boundary);
        self
    }

    pub fn ticket(&self) -> Ticket {
        self.ticket
    }

    pub fn accepted(&self) -> &CanvasV2 {
        &self.accepted
    }

    /// This returns an entirely checked proposal without consuming IDs.
    pub fn preview(&self, request: &Place<'_>) -> Result<Self> {
        if request.ticket != self.ticket {
            return Err("H2_EDIT_REVISION stale revision, identity or allocation ticket".into());
        }
        let next_revision = self
            .ticket
            .revision
            .checked_add(1)
            .ok_or("H2_EDIT_COUNTER revision exhausted")?;
        let next_instance = self
            .ticket
            .next_instance
            .0
            .checked_add(1)
            .ok_or("H2_EDIT_COUNTER instance IDs exhausted")?;
        if request.feeds.len() > CROSSINGS || request.receivers.len() > CROSSINGS {
            return Err("H2_EDIT_LIMIT too many explicit ports".into());
        }
        let count = request.feeds.len() + request.receivers.len();
        if count > CROSSINGS {
            return Err("H2_EDIT_LIMIT too many explicit cuts".into());
        }
        let stop_wire = self
            .ticket
            .first_boundary
            .0
            .checked_add(count as u32)
            .ok_or("H2_EDIT_COUNTER wire IDs exhausted")?;
        let mut fresh = self.ticket.first_boundary.0..stop_wire;
        let taken = self.ticket.next_instance;

        let original = &self.accepted.draft;
        let definition = original
            .definitions
            .get(&request.definition)
            .ok_or("H2_EDIT_OWNER no such definition")?;
        let flat = original.flatten()?;
        let root_type = |port: PortId| -> Result<&Port> {
            let name = flat
                .node_names
                .get(&NodeOrigin::Root(port.node))
                .ok_or("H2_EDIT_OWNER endpoint is not root-owned")?;
            actual_port(&flat.graph, name, port)
        };
        let mut boundary = original.boundary.clone();
        let mut fed = BTreeSet::new();
        for feed in request.feeds {
            let alias = definition
                .inputs
                .get(&feed.alias)
                .ok_or("H2_EDIT_ALIAS not a definition inlet")?;
            if !fed.insert(feed.alias) {
                return Err("H2_EDIT_CUT duplicate feed".into());
            }
            if feed.from_root.side != PortSide::Output
                || *root_type(feed.from_root)? != alias.port_type
            {
                return Err("H2_EDIT_TYPE incompatible typed feed".into());
            }
            let id = ConnectionId(fresh.next().ok_or("H2_EDIT_COUNTER missing feed ID")?);
            if boundary
                .insert(
                    id,
                    BoundaryWire {
                        from: Endpoint::Root(feed.from_root),
                        to: Endpoint::Instance {
                            instance: taken,
                            port: feed.alias,
                        },
                    },
                )
                .is_some()
            {
                return Err("H2_EDIT_COUNTER conflicting feed wire ID".into());
            }
        }
        if !definition.inputs.keys().copied().eq(fed) {
            return Err("H2_EDIT_CUT not every inlet is explicitly driven".into());
        }

        let original_wires: BTreeMap<_, _> =
            original.root.connections().map(|w| (w.id, *w)).collect();
        let mut retargeted = BTreeSet::new();
        let mut used = BTreeSet::new();
        let mut root = Editor::new(original.root.clone());
        for receive in request.receivers {
            let alias = definition
                .outputs
                .get(&receive.alias)
                .ok_or("H2_EDIT_ALIAS not a definition outlet")?;
            let old = receive.replace;
            if original_wires.get(&old.id) != Some(&old) || !retargeted.insert(old.id) {
                return Err(
                    "H2_EDIT_OWNER replacement requires the exact selected root-to-root driver"
                        .into(),
                );
            }
            if old.to.side != PortSide::Input || *root_type(old.to)? != alias.port_type {
                return Err("H2_EDIT_TYPE incompatible typed receiver".into());
            }
            used.insert(receive.alias);
            root.apply(Edit::Disconnect { id: old.id })?;
            let id = ConnectionId(fresh.next().ok_or("H2_EDIT_COUNTER missing receiver ID")?);
            if boundary
                .insert(
                    id,
                    BoundaryWire {
                        from: Endpoint::Instance {
                            instance: taken,
                            port: receive.alias,
                        },
                        to: Endpoint::Root(old.to),
                    },
                )
                .is_some()
            {
                return Err("H2_EDIT_COUNTER conflicting receiver wire ID".into());
            }
        }
        if !definition.outputs.keys().copied().eq(used) {
            return Err("H2_EDIT_CUT not every outlet has an explicit consumer".into());
        }

        let mut accepted = self.accepted.clone();
        accepted.draft.root = root.into_document();
        accepted.draft.boundary = boundary;
        if accepted
            .draft
            .instances
            .insert(taken, request.definition)
            .is_some()
            || accepted
                .instance_positions
                .insert(taken, request.position)
                .is_some()
        {
            return Err("H2_EDIT_COUNTER conflicting instance ID".into());
        }
        accepted.encode()?;
        Ok(Self {
            accepted,
            ticket: Ticket {
                revision: next_revision,
                guid: self.ticket.guid,
                next_instance: InstanceId(next_instance),
                first_boundary: ConnectionId(stop_wire),
            },
        })
    }

    /// The caller transfers ownership only after full validation. No failed
    /// intent changes the accepted graph, layout, revision or counters.
    pub fn place(&mut self, request: &Place<'_>) -> Result<()> {
        let next = self.preview(request)?;
        *self = next;
        Ok(())
    }
}
