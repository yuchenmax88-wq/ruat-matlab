//! Private native authoring protocol. Validation stays in the real Graph
//! compiler and the bounded hierarchy authoring module. No I/O or file path.
use super::{decimal, signed_decimal};
use crate::report::quote;
use ruat::{
    Result,
    graph::{Graph, Port},
    graph_document::{
        Connection, ConnectionId, GraphDocument, NodeId, PortId, PortSide, Position,
        subsystem::{
            DefinitionId, InstanceId, NodeOrigin,
            authoring::{
                Feed, Group, Place, PlacementSession, Receive, Ticket, TypedAlias, extract,
            },
            codec::{CanvasV2, DocumentGuid},
        },
    },
};

pub(super) struct GroupOffer {
    pub(super) id: u64,
    pub(super) original: String,
    node: NodeId,
    guid: DocumentGuid,
    position: Position,
    cut: Vec<Connection>,
    input: TypedAlias,
    output: TypedAlias,
}

fn number(text: &str) -> Result<u32> {
    decimal(text)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n != 0)
        .ok_or_else(|| "H2_EDIT_ID expected canonical nonzero u32".into())
}

fn port_index(text: &str) -> Result<u16> {
    decimal(text)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| "H2_EDIT_TYPE expected canonical u16 port".into())
}

fn guid(text: &str) -> Result<DocumentGuid> {
    if text.len() != 32 || !text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return Err("H2_EDIT_ID expected lowercase 32-digit owner GUID".into());
    }
    let mut result = [0; 16];
    for (index, byte) in result.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .map_err(|_| "H2_EDIT_ID invalid owner GUID")?;
    }
    if result == [0; 16] {
        return Err("H2_EDIT_ID nil owner GUID".into());
    }
    Ok(DocumentGuid(result))
}

fn actual_port(graph: &Graph, name: &str, endpoint: PortId) -> Option<Port> {
    let block = graph.blocks().find(|b| b.id == name)?;
    match endpoint.side {
        PortSide::Input => &block.inputs,
        PortSide::Output => &block.outputs,
    }
    .get(usize::from(endpoint.index))
    .copied()
}

fn edge(wire: Connection) -> String {
    format!(
        r#"{{"id":{},"from":{},"out":{},"to":{},"in":{}}}"#,
        wire.id.0, wire.from.node.0, wire.from.index, wire.to.node.0, wire.to.index,
    )
}

fn typed_port(port: Port) -> String {
    let dims = port.dimension.exponents().map(|n| n.to_string()).join(",");
    format!(
        r#"{{"kind":{},"width":{},"dimension":[{dims}]}}"#,
        quote(&format!("{:?}", port.kind)),
        port.width,
    )
}

impl GroupOffer {
    pub(super) fn preview(
        owner: &GraphDocument,
        issuance: u64,
        selected: &str,
        owner_guid: &str,
    ) -> Result<(Self, String)> {
        let id = NodeId(number(selected)?);
        let block = owner
            .node(id)
            .ok_or("H2_EDIT_OWNER select a real root primitive")?;
        let graph = owner.compile().map_err(|err| err.to_string())?;
        let real = graph
            .blocks()
            .find(|b| b.id == block.name)
            .ok_or("H2_EDIT_OWNER compiled primitive missing")?;
        if real.inputs.len() != 1 || real.outputs.len() != 1 {
            return Err(
                "H2_EDIT_TYPE first native Group requires one typed inlet and one typed outlet"
                    .into(),
            );
        }
        let input = TypedAlias {
            id: 1,
            local: PortId::input(id, 0),
            port_type: real.inputs[0],
        };
        let output = TypedAlias {
            id: 1,
            local: PortId::output(id, 0),
            port_type: real.outputs[0],
        };
        let cut = owner
            .connections()
            .filter(|w| (w.from.node == id) != (w.to.node == id))
            .copied()
            .collect::<Vec<_>>();
        let proposal = Self {
            id: issuance,
            original: owner.encode(),
            node: id,
            guid: guid(owner_guid)?,
            position: block.position,
            cut,
            input,
            output,
        };
        // Prove this exact proposal compiles, but do not retain an alternate
        // editor, a flat projection, or a mutable candidate between requests.
        proposal.materialize(owner, issuance)?;
        let cuts = proposal
            .cut
            .iter()
            .map(|w| edge(*w))
            .collect::<Vec<_>>()
            .join(",");
        let plan = format!(
            r#"{{"schema":1,"offer":"{issuance}","node":{},"name":{},"inlet":{},"outlet":{},"cuts":[{cuts}]}}"#,
            id.0,
            quote(&block.name),
            typed_port(input.port_type),
            typed_port(output.port_type),
        );
        Ok((proposal, plan))
    }

    pub(super) fn materialize(&self, owner: &GraphDocument, id: u64) -> Result<CanvasV2> {
        if self.id != id || self.original != owner.encode() {
            return Err(
                "H2_EDIT_REVISION the flat graph changed after the typed cut was offered".into(),
            );
        }
        // Issuance acts as the validation lease in the pure adapter; no
        // flat authority command can intervene and revive this exact offer.
        let lease =
            u32::try_from(id).map_err(|_| "H2_EDIT_COUNTER offer exceeds flat lease limit")?;
        extract(
            owner,
            lease,
            &Group {
                expected_revision: lease,
                guid: self.guid,
                instance: InstanceId(1),
                definition: DefinitionId(1),
                position: self.position,
                nodes: &[self.node],
                cut: &self.cut,
                inputs: &[self.input],
                outputs: &[self.output],
            },
        )
    }
}

pub(super) fn placement_options(
    canvas: &CanvasV2,
    revision: u32,
    definition: &str,
) -> Result<String> {
    let definition = DefinitionId(number(definition)?);
    let local = canvas
        .draft
        .definitions
        .get(&definition)
        .ok_or("H2_EDIT_OWNER no such definition")?;
    let (Some((&input_id, input)), Some((&output_id, output))) = (
        local.inputs.first_key_value(),
        local.outputs.first_key_value(),
    ) else {
        return Err("H2_EDIT_TYPE missing typed placement border".into());
    };
    if local.inputs.len() != 1 || local.outputs.len() != 1 {
        return Err(
            "H2_EDIT_TYPE first native Place requires one typed inlet and one typed outlet".into(),
        );
    }
    let projected = canvas.draft.flatten()?;
    let root = &canvas.draft.root;
    let mut feeds = Vec::new();
    let mut receivers = Vec::new();
    for node in root.nodes() {
        let name = projected
            .node_names
            .get(&NodeOrigin::Root(node.id))
            .ok_or("H2_EDIT_OWNER missing root component")?;
        let block = projected
            .graph
            .blocks()
            .find(|b| b.id == *name)
            .ok_or("H2_EDIT_OWNER missing compiled root component")?;
        for (slot, &port) in block.outputs.iter().enumerate() {
            if port == input.port_type {
                feeds.push(format!(
                    r#"{{"node":{},"port":{slot},"name":{}}}"#,
                    node.id.0,
                    quote(&node.name),
                ));
            }
        }
    }
    for wire in root.connections() {
        let FromTo { from, to } = wire_names(root, *wire)?;
        if actual_port(&projected.graph, to, wire.to) == Some(output.port_type) {
            receivers.push(format!(
                r#"{{"edge":{},"fromName":{},"toName":{}}}"#,
                edge(*wire),
                quote(from),
                quote(to),
            ));
        }
    }
    const MAX_CHOICES: usize = 4096;
    if feeds.is_empty()
        || receivers.is_empty()
        || feeds.len() > MAX_CHOICES
        || receivers.len() > MAX_CHOICES
    {
        return Err(
            "H2_EDIT_CUT needs bounded named source ports and root-to-root replacement edges"
                .into(),
        );
    }
    let answer = format!(
        r#"{{"schema":1,"revision":{revision},"definition":{},"inputAlias":{input_id},"outputAlias":{output_id},"inlet":{},"outlet":{},"feeds":[{}],"receivers":[{}]}}"#,
        definition.0,
        typed_port(input.port_type),
        typed_port(output.port_type),
        feeds.join(","),
        receivers.join(","),
    );
    if answer.len() > 1024 * 1024 {
        return Err("H2_EDIT_LIMIT placement choices exceed 1 MiB".into());
    }
    Ok(answer)
}

struct FromTo<'a> {
    from: &'a str,
    to: &'a str,
}

fn wire_names(root: &GraphDocument, wire: Connection) -> Result<FromTo<'_>> {
    Ok(FromTo {
        from: &root
            .node(wire.from.node)
            .ok_or("H2_EDIT_OWNER missing root source")?
            .name,
        to: &root
            .node(wire.to.node)
            .ok_or("H2_EDIT_OWNER missing root receiver")?
            .name,
    })
}

pub(super) struct PlacementResult {
    pub(super) next: CanvasV2,
    pub(super) ticket: Ticket,
    pub(super) instance: InstanceId,
    pub(super) definition: DefinitionId,
    pub(super) feed: Feed,
    pub(super) receiver: Receive,
}

impl PlacementResult {
    pub(super) fn receipt(&self, revision: u32, frame: &str) -> String {
        format!(
            r#"{{"schema":1,"kind":"place","revision":{revision},"instance":{},"definition":{},"inlet":{},"outlet":{},"feedNode":{},"feedPort":{},"replaced":{},"frame":{frame}}}"#,
            self.instance.0,
            self.definition.0,
            self.feed.alias,
            self.receiver.alias,
            self.feed.from_root.node.0,
            self.feed.from_root.index,
            edge(self.receiver.replace),
        )
    }
}

pub(super) fn place(
    accepted: &CanvasV2,
    revision: u32,
    instance_floor: InstanceId,
    wire_floor: ConnectionId,
    fields: &[&str],
) -> Result<PlacementResult> {
    let [
        definition,
        input_alias,
        output_alias,
        feed_node,
        feed_slot,
        wire,
        from,
        out_slot,
        to,
        in_slot,
        x,
        y,
    ] = *fields
    else {
        return Err(
            "H2_EDIT_CUT expected exactly one explicit input and one named root driver replacement"
                .into(),
        );
    };
    let definition = DefinitionId(number(definition)?);
    let position = Position {
        x: signed_decimal(x).ok_or("H2_EDIT_TYPE invalid placement x")?,
        y: signed_decimal(y).ok_or("H2_EDIT_TYPE invalid placement y")?,
    };
    let feed = Feed {
        alias: port_index(input_alias)?,
        from_root: PortId::output(NodeId(number(feed_node)?), port_index(feed_slot)?),
    };
    let receiver = Receive {
        alias: port_index(output_alias)?,
        replace: Connection {
            id: ConnectionId(number(wire)?),
            from: PortId::output(NodeId(number(from)?), port_index(out_slot)?),
            to: PortId::input(NodeId(number(to)?), port_index(in_slot)?),
        },
    };
    let starting = PlacementSession::new(accepted.clone(), revision)?
        .with_minimum_cursors(instance_floor, wire_floor);
    let ticket = starting.ticket();
    let approved = starting.preview(&Place {
        ticket,
        definition,
        position,
        feeds: &[feed],
        receivers: &[receiver],
    })?;
    Ok(PlacementResult {
        next: approved.accepted().clone(),
        ticket: approved.ticket(),
        instance: ticket.next_instance,
        definition,
        feed,
        receiver,
    })
}
