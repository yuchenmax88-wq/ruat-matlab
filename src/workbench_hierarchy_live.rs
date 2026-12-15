//! Native-only v2 view and layout authoring. The accepted CanvasV2 is the only
//! editable source. A Graph is projected only for validation or simulation.
use super::authoring;
use super::{Session, decimal, evaluate, seal_wave, signed_decimal, wave_page};
use crate::report::quote;
use ruat::{
    Result,
    graph::Graph,
    graph_document::{
        ConnectionId, Edit, Editor, GraphDocument, Node, NodeId, Position,
        subsystem::{Alias, Endpoint, InstanceId, codec::CanvasV2},
    },
};
use std::fmt::Write as _;

const HISTORY: usize = 12;
const FRAME_MAX: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub(super) struct HierarchySession {
    accepted: Option<CanvasV2>,
    revision: u32,
    undo: Vec<CanvasV2>,
    redo: Vec<CanvasV2>,
    run: Session,
    topology: Option<TopologyWitness>,
    instance_floor: u32,
    wire_floor: u32,
}

struct TopologyWitness {
    before: CanvasV2,
    after: CanvasV2,
    at_after: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Primitive(NodeId),
    Instance(InstanceId),
}

struct Item<'a> {
    owner: Owner,
    node: Option<&'a Node>,
    position: Position,
    shape: (usize, usize),
}

fn number(text: &str) -> Result<u32> {
    decimal(text)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| "H_VIEW expected an unsigned canonical ID".into())
}

fn fragment(canvas: &CanvasV2, scope: u32) -> Result<&GraphDocument> {
    if scope == 0 {
        return Ok(&canvas.draft.root);
    }
    canvas
        .draft
        .instances
        .get(&InstanceId(scope))
        .and_then(|definition| canvas.draft.definitions.get(definition))
        .map(|definition| &definition.document)
        .ok_or_else(|| "H_VIEW unknown subsystem instance".into())
}

fn scene_items(canvas: &CanvasV2, scope: u32) -> Result<Vec<Item<'_>>> {
    let doc = fragment(canvas, scope)?;
    let mut items = Vec::new();
    for (id, shape) in doc.declared_port_counts() {
        let node = doc.node(id).ok_or("H_VIEW node identity")?;
        let shape = shape.ok_or("H_VIEW expected a checked primitive port shape")?;
        items.push(Item {
            owner: Owner::Primitive(id),
            node: Some(node),
            position: node.position,
            shape,
        });
    }
    if scope == 0 {
        for (&instance, &definition) in &canvas.draft.instances {
            let def = &canvas.draft.definitions[&definition];
            items.push(Item {
                owner: Owner::Instance(instance),
                node: None,
                position: canvas.instance_positions[&instance],
                shape: (def.inputs.len(), def.outputs.len()),
            });
        }
    }
    if items.len() > 512 {
        return Err("H_VIEW beyond the native view node limit".into());
    }
    Ok(items)
}

fn handle(items: &[Item<'_>], owner: Owner) -> Result<usize> {
    items
        .iter()
        .position(|item| item.owner == owner)
        .map(|index| index + 1)
        .ok_or_else(|| "H_VIEW unknown visual endpoint".into())
}

fn endpoint(
    canvas: &CanvasV2,
    items: &[Item<'_>],
    end: Endpoint,
    output: bool,
) -> Result<(usize, usize)> {
    match end {
        Endpoint::Root(port) => Ok((
            handle(items, Owner::Primitive(port.node))?,
            usize::from(port.index),
        )),
        Endpoint::Instance { instance, port } => {
            let def = &canvas.draft.definitions[&canvas.draft.instances[&instance]];
            let aliases = if output { &def.outputs } else { &def.inputs };
            let slot = aliases
                .keys()
                .position(|&alias| alias == port)
                .ok_or("H_VIEW unknown typed alias")?;
            Ok((handle(items, Owner::Instance(instance))?, slot))
        }
    }
}

fn alias_json(
    aliases: &std::collections::BTreeMap<u16, Alias>,
    visible_side: &'static str,
    instance: u32,
    definition: u32,
    target: &mut Vec<String>,
) {
    for (slot, (&id, alias)) in aliases.iter().enumerate() {
        let exponents = alias.port_type.dimension.exponents();
        let dimension = exponents.map(|x| x.to_string()).join(",");
        target.push(format!(
            r#"{{"instance":{instance},"definition":{definition},"side":"{visible_side}","slot":{slot},"alias":{id},"node":{},"port":{},"kind":{},"width":{},"dimension":[{dimension}]}}"#,
            alias.local.node.0,
            alias.local.index,
            quote(&format!("{:?}", alias.port_type.kind)),
            alias.port_type.width,
        ));
    }
}

fn frame(canvas: &CanvasV2, revision: u32, scope: u32, undo: bool, redo: bool) -> Result<String> {
    let raw = String::from_utf8(canvas.encode()?).map_err(|_| "H_VIEW invalid canonical UTF-8")?;
    let flat = canvas.draft.flatten()?;
    let doc = fragment(canvas, scope)?;
    let root = &canvas.draft.root;
    let (dt, end) = root.time().unwrap_or(("", ""));
    let solver = root
        .solver()
        .map_or_else(String::new, |options| options.join(" "));
    let items = scene_items(canvas, scope)?;
    let mut nodes = Vec::with_capacity(items.len());
    let mut identities = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let id = index + 1;
        let (kind, stable_id, definition, name, unit, args) = match (item.owner, item.node) {
            (Owner::Primitive(key), Some(node)) => (
                "primitive",
                key.0,
                0,
                node.name.clone(),
                node.unit.clone(),
                node.args.join(" "),
            ),
            (Owner::Instance(key), None) => (
                "instance",
                key.0,
                canvas.draft.instances[&key].0,
                format!("Subsystem #{}", key.0),
                "-".to_string(),
                String::new(),
            ),
            _ => return Err("H_VIEW invalid typed identity".into()),
        };
        let block = item.node.map_or("subsystem", |node| node.kind.as_str());
        identities.push(format!(
            r#"{{"handle":{id},"scope":{scope},"kind":"{kind}","id":{stable_id},"definition":{definition}}}"#,
        ));
        nodes.push(format!(
            r#"{{"id":{id},"name":{},"kind":{},"unit":{},"args":{},"x":{},"y":{},"inputs":{},"outputs":{}}}"#,
            quote(&name),
            quote(block),
            quote(&unit),
            quote(&args),
            item.position.x,
            item.position.y,
            item.shape.0,
            item.shape.1,
        ));
    }
    let mut wires = Vec::new();
    for w in doc.connections() {
        let from = handle(&items, Owner::Primitive(w.from.node))?;
        let to = handle(&items, Owner::Primitive(w.to.node))?;
        let id = wires.len() + 1;
        wires.push(format!(
            r#"{{"id":{id},"from":{from},"output":{},"to":{to},"input":{}}}"#,
            w.from.index, w.to.index,
        ));
    }
    if scope == 0 {
        for w in canvas.draft.boundary.values() {
            let (from, output) = endpoint(canvas, &items, w.from, true)?;
            let (to, input) = endpoint(canvas, &items, w.to, false)?;
            let id = wires.len() + 1;
            wires.push(format!(
                r#"{{"id":{id},"from":{from},"output":{output},"to":{to},"input":{input}}}"#,
            ));
        }
    }
    if wires.len() > 4096 {
        return Err("H_VIEW beyond the native view wire limit".into());
    }
    let mut aliases = Vec::new();
    let mut instances = Vec::new();
    for (&instance, &definition) in &canvas.draft.instances {
        instances.push(format!(
            r#"{{"instance":{},"definition":{}}}"#,
            instance.0, definition.0,
        ));
        if scope == 0 || scope == instance.0 {
            let def = &canvas.draft.definitions[&definition];
            alias_json(&def.inputs, "input", instance.0, definition.0, &mut aliases);
            alias_json(
                &def.outputs,
                "output",
                instance.0,
                definition.0,
                &mut aliases,
            );
        }
    }
    let channels = channels(&flat.graph);
    let guid = raw
        .lines()
        .nth(1)
        .and_then(|v| v.strip_prefix("canvas "))
        .ok_or("H_VIEW invalid canonical identity")?;
    let result = format!(
        concat!(
            r#"{{"schema":1,"revision":{revision},"scope":{scope},"guid":{},"undo":{undo},"redo":{redo},"#,
            r#""text":{},"rootSource":{},"dt":{},"end":{},"solver":{},"channels":[{channels}],"#,
            r#""identities":[{}],"instances":[{}],"aliases":[{}],"#,
            r#""scene":{{"nodes":[{}],"wires":[{}],"error":null,"target":null,"port":null,"relatedWires":[]}}}}"#
        ),
        quote(guid),
        quote(&raw),
        quote(&flat.source),
        quote(dt),
        quote(end),
        quote(&solver),
        identities.join(","),
        instances.join(","),
        aliases.join(","),
        nodes.join(","),
        wires.join(","),
        revision = revision,
        scope = scope,
        undo = undo,
        redo = redo,
        channels = channels,
    );
    if result.len() > FRAME_MAX {
        return Err("H_VIEW encoded native frame exceeds 2 MiB".into());
    }
    Ok(result)
}

fn channels(graph: &Graph) -> String {
    let mut result = String::new();
    for scope in graph.waveform_descriptions() {
        if !result.is_empty() {
            result.push(',');
        }
        let _ = write!(
            result,
            r#"{{"name":{},"unit":{}}}"#,
            quote(&scope.id),
            quote(&scope.unit),
        );
    }
    result
}

fn push(history: &mut Vec<CanvasV2>, old: CanvasV2) {
    if history.len() == HISTORY {
        history.remove(0);
    }
    history.push(old);
}

impl HierarchySession {
    pub(super) fn promoted(canvas: CanvasV2) -> Result<(Self, String)> {
        let reply = frame(&canvas, 1, 0, false, false)?;
        Ok((
            Self {
                accepted: Some(canvas),
                revision: 1,
                ..Self::default()
            },
            reply,
        ))
    }

    pub(super) fn evaluate(&mut self, command: &str) -> Result<String> {
        let input = command.split('\0').collect::<Vec<_>>();
        if let ["h-load", text] = input.as_slice() {
            if self.accepted.is_some() {
                return Err("H_VIEW a live hierarchy cannot be replaced".into());
            }
            let draft = CanvasV2::decode(text.as_bytes())?;
            let reply = frame(&draft, 1, 0, false, false)?;
            self.accepted = Some(draft);
            self.revision = 1;
            return Ok(reply);
        }
        let canvas = self.accepted.as_ref().ok_or("H_VIEW no loaded hierarchy")?;
        match input.as_slice() {
            ["save"] => {
                let raw = String::from_utf8(canvas.encode()?)
                    .map_err(|_| "H_VIEW invalid canonical UTF-8")?;
                Ok(format!(r#"{{"text":{}}}"#, quote(&raw)))
            }
            ["h-view", revision, scope] => {
                self.require_revision(revision)?;
                frame(
                    canvas,
                    self.revision,
                    number(scope)?,
                    !self.undo.is_empty(),
                    !self.redo.is_empty(),
                )
            }
            ["h-move", revision, scope, key, x, y, spacing] => {
                self.require_revision(revision)?;
                if self.run.native_running() {
                    return Err("H_VIEW pause the current simulation before editing".into());
                }
                let scope = number(scope)?;
                let key = number(key)?;
                let space = signed_decimal(spacing).ok_or("H_VIEW invalid snap spacing")?;
                let position = Position {
                    x: signed_decimal(x).ok_or("H_VIEW invalid x")?,
                    y: signed_decimal(y).ok_or("H_VIEW invalid y")?,
                }
                .snap(space)?;
                let items = scene_items(canvas, scope)?;
                let target = key
                    .checked_sub(1)
                    .and_then(|i| items.get(i as usize))
                    .ok_or("H_VIEW unknown visual move target")?;
                if target.position == position {
                    return Err("H_VIEW position is unchanged".into());
                }
                let mut next = canvas.clone();
                match target.owner {
                    Owner::Instance(id) => {
                        next.instance_positions.insert(id, position);
                    }
                    Owner::Primitive(id) => {
                        let doc = if scope == 0 {
                            &mut next.draft.root
                        } else {
                            let definition = next.draft.instances[&InstanceId(scope)];
                            &mut next
                                .draft
                                .definitions
                                .get_mut(&definition)
                                .ok_or("H_VIEW missing definition")?
                                .document
                        };
                        let mut editor = Editor::new(doc.clone());
                        editor.apply(Edit::MoveNode { id, position })?;
                        *doc = editor.into_document();
                    }
                }
                let expected = canvas.draft.flatten()?;
                if next.draft.flatten()?.source != expected.source {
                    return Err("H_VIEW move changed the authoritative model".into());
                }
                let revision = self.next_revision()?;
                let reply = frame(&next, revision, scope, true, false)?;
                let old = self
                    .accepted
                    .replace(next)
                    .ok_or("H_VIEW no loaded hierarchy")?;
                push(&mut self.undo, old);
                self.redo.clear();
                self.revision = revision;
                self.run.native_stop();
                Ok(reply)
            }
            [verb @ ("h-undo" | "h-redo"), revision, scope] => {
                self.require_revision(revision)?;
                if self.run.native_running() {
                    return Err("H_VIEW pause the current simulation before editing".into());
                }
                let scope = number(scope)?;
                let undoing = *verb == "h-undo";
                let next = (if undoing { &self.undo } else { &self.redo })
                    .last()
                    .ok_or("H_VIEW requested history is empty")?;
                let revision = self.next_revision()?;
                let reply = frame(
                    next,
                    revision,
                    scope,
                    !undoing || self.undo.len() > 1,
                    undoing || self.redo.len() > 1,
                )?;
                let restored = (if undoing {
                    &mut self.undo
                } else {
                    &mut self.redo
                })
                .pop()
                .ok_or("H_VIEW requested history is empty")?;
                let old = self
                    .accepted
                    .replace(restored)
                    .ok_or("H_VIEW no loaded hierarchy")?;
                push(
                    if undoing {
                        &mut self.redo
                    } else {
                        &mut self.undo
                    },
                    old,
                );
                self.revision = revision;
                self.run.native_stop();
                Ok(reply)
            }
            ["h-place-options", revision, definition] => {
                self.require_revision(revision)?;
                authoring::placement_options(canvas, self.revision, definition)
            }
            ["h-place", revision, fields @ ..] => {
                self.require_revision(revision)?;
                if self.run.native_running() {
                    return Err(
                        "H2_EDIT_REVISION pause the solver before placing a subsystem".into(),
                    );
                }
                let result = authoring::place(
                    canvas,
                    self.revision,
                    InstanceId(self.instance_floor),
                    ConnectionId(self.wire_floor),
                    fields,
                )?;
                let revision = self.next_revision()?;
                if result.ticket.revision != revision || result.ticket.guid != canvas.guid {
                    return Err("H2_EDIT_REVISION placement proposal has the wrong owner".into());
                }
                let new_frame = frame(&result.next, revision, 0, false, false)?;
                let reply = result.receipt(revision, &new_frame);
                if reply.len() > FRAME_MAX + 4096 {
                    return Err("H2_EDIT_LIMIT bounded placement receipt exceeded".into());
                }
                let witness = TopologyWitness {
                    before: canvas.clone(),
                    after: result.next.clone(),
                    at_after: true,
                };
                self.accepted = Some(result.next);
                self.topology = Some(witness);
                self.instance_floor = result.ticket.next_instance.0;
                self.wire_floor = result.ticket.first_boundary.0;
                self.undo.clear();
                self.redo.clear();
                self.revision = revision;
                self.run.native_stop();
                Ok(reply)
            }
            [verb @ ("h-undo-place" | "h-redo-place"), revision] => {
                self.require_revision(revision)?;
                if self.run.native_running() {
                    return Err(
                        "H2_EDIT_REVISION pause the solver before restoring placement".into(),
                    );
                }
                let undoing = *verb == "h-undo-place";
                let state = self
                    .topology
                    .as_ref()
                    .ok_or("H2_EDIT_REVISION no accepted placement")?;
                if state.at_after != undoing
                    || canvas != if undoing { &state.after } else { &state.before }
                {
                    return Err(
                        "H2_EDIT_REVISION restore requires exact current placement state".into(),
                    );
                }
                let revision = self.next_revision()?;
                let next = (if undoing { &state.before } else { &state.after }).clone();
                let restored = frame(&next, revision, 0, false, false)?;
                self.accepted = Some(next);
                // Keep both cursor watermarks. Undo may remove structure;
                // only Redo may intentionally restore those exact identities.
                self.topology.as_mut().expect("verified placement").at_after = !undoing;
                self.undo.clear();
                self.redo.clear();
                self.revision = revision;
                self.run.native_stop();
                Ok(restored)
            }
            ["live-new"] => self.run.native_start_graph(canvas.draft.flatten()?.graph),
            ["live-status" | "live-step" | "live-advance" | "live-resume" | "live-pause"] => {
                evaluate(&mut self.run, command)
            }
            ["native-wave-page", start, limit] => wave_page(&self.run, start, limit),
            ["native-live-seal"] => seal_wave(&mut self.run),
            ["native-live-stop"] => {
                self.run.native_stop();
                Ok(r#"{"schema":1,"status":"stopped"}"#.to_string())
            }
            _ => Err("H_VIEW command not supported for v2 hierarchy".into()),
        }
    }

    fn require_revision(&self, value: &str) -> Result<()> {
        if number(value)? != self.revision {
            return Err("H_VIEW stale hierarchy revision".into());
        }
        Ok(())
    }

    fn next_revision(&self) -> Result<u32> {
        self.revision
            .checked_add(1)
            .ok_or_else(|| "H_VIEW hierarchy revision exhausted".into())
    }
}
