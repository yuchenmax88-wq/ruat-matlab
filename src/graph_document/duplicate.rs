//! Atomic same-document duplication. This is a draft edit, not a
//! compiler transform, a clipboard format or a subsystem definition.
use super::{ConnectionId, Editor, NODE_LIMIT, NodeId, Position, WIRE_LIMIT};
use crate::{Result, identifier, number};
use std::collections::{BTreeMap, BTreeSet};

/// Stable ID mapping for this one successful editor transaction. Cut
/// connections are reported by original ID, not copied into the result.
#[derive(Debug, PartialEq, Eq)]
pub struct DuplicateReceipt {
    pub nodes: BTreeMap<NodeId, NodeId>,
    pub connections: BTreeMap<ConnectionId, ConnectionId>,
    pub events: BTreeMap<String, String>,
    pub omitted_incoming: Vec<ConnectionId>,
    pub omitted_outgoing: Vec<ConnectionId>,
}

impl Editor {
    /// Duplicate selected nodes and their induced connections in this
    /// document, offset by one common world-coordinate delta. A boundary
    /// connection is never recreated implicitly; its cloned input can
    /// remain a structurally valid but non-executable draft.
    ///
    /// An event is owned by its target node. Only the current v1 local
    /// integrator reset with literal finite threshold/reset is recognized.
    /// Unknown rules in the selected set reject the whole operation. No
    /// history, counters or document are changed on rejected edits.
    pub fn duplicate_subgraph(
        &mut self,
        selected: &[NodeId],
        dx: i32,
        dy: i32,
    ) -> Result<DuplicateReceipt> {
        if selected.is_empty() || selected.len() > NODE_LIMIT {
            return Err("D_DUPLICATE_SELECTION choose one or more valid nodes".into());
        }
        let chosen: BTreeSet<_> = selected.iter().copied().collect();
        if chosen.len() != selected.len() {
            return Err("D_DUPLICATE_SELECTION repeated node identity".into());
        }

        let doc = &self.document;
        let mut positions = BTreeMap::new();
        for &id in &chosen {
            let original = doc
                .nodes
                .get(&id)
                .ok_or("D_DUPLICATE_SELECTION unknown node identity")?;
            let x = original.position.x.checked_add(dx);
            let y = original.position.y.checked_add(dy);
            let (Some(x), Some(y)) = (x, y) else {
                return Err("D_POSITION duplicate layout offset overflow".into());
            };
            let position = Position { x, y };
            position.validate()?;
            positions.insert(id, position);
        }

        let mut receipt = DuplicateReceipt {
            nodes: BTreeMap::new(),
            connections: BTreeMap::new(),
            events: BTreeMap::new(),
            omitted_incoming: Vec::new(),
            omitted_outgoing: Vec::new(),
        };
        let mut internal = Vec::new();
        for &wire in doc.connections.values() {
            match (
                chosen.contains(&wire.from.node),
                chosen.contains(&wire.to.node),
            ) {
                (true, true) => internal.push(wire),
                (false, true) => receipt.omitted_incoming.push(wire.id),
                (true, false) => receipt.omitted_outgoing.push(wire.id),
                (false, false) => (),
            }
        }
        let events = doc
            .events
            .values()
            .filter(|event| chosen.contains(&event.node))
            .collect::<Vec<_>>();
        if doc.nodes.len() + chosen.len() > NODE_LIMIT
            || doc.connections.len() + internal.len() > WIRE_LIMIT
            || doc.events.len() + events.len() > 64
        {
            return Err("D_LIMIT duplication exceeds a document item limit".into());
        }
        for event in &events {
            let threshold = number(&event.threshold);
            let reset = number(&event.reset);
            if doc.nodes[&event.node].kind != "integrator"
                || !matches!(event.direction.as_str(), "rising" | "falling")
                || !matches!((threshold, reset), (Ok(a), Ok(b)) if a != b)
            {
                return Err(format!(
                    "D_DUPLICATE_EVENT {} is not a supported local integrator reset",
                    event.name
                ));
            }
        }

        let mut new = doc.clone();
        let mut node_names = doc.nodes.values().map(|item| item.name.clone()).collect();
        for (origin, position) in positions {
            let mut clone = doc.nodes[&origin].clone();
            clone.id = new.new_node_id()?;
            clone.name = copy_name(&clone.name, &mut node_names)?;
            clone.position = position;
            receipt.nodes.insert(origin, clone.id);
            new.nodes.insert(clone.id, clone);
        }
        for mut wire in internal {
            let origin = wire.id;
            wire.id = new.new_connection_id()?;
            wire.from.node = receipt.nodes[&wire.from.node];
            wire.to.node = receipt.nodes[&wire.to.node];
            receipt.connections.insert(origin, wire.id);
            new.connections.insert(wire.id, wire);
        }
        let mut event_names: BTreeSet<_> = doc.events.keys().cloned().collect();
        for original in events {
            let mut event = (*original).clone();
            event.name = copy_name(&event.name, &mut event_names)?;
            event.node = receipt.nodes[&event.node];
            receipt
                .events
                .insert(original.name.clone(), event.name.clone());
            new.events.insert(event.name.clone(), event);
        }
        // Validate all final structure, including actual encoded size, only
        // on the candidate. This is the same one-entry transaction as apply.
        self.commit(new)?;
        Ok(receipt)
    }
}

fn copy_name(source: &str, used: &mut BTreeSet<String>) -> Result<String> {
    debug_assert!(identifier(source));
    // All source names are bounded ASCII. Reserve the complete suffix before
    // truncating the stem, including changing suffix length at 10, 100, etc.
    for serial in 1..=used.len() + 1 {
        let suffix = if serial == 1 {
            "_copy".to_string()
        } else {
            format!("_copy{serial}")
        };
        let end = source.len().min(48 - suffix.len());
        let candidate = format!("{}{suffix}", &source[..end]);
        if used.insert(candidate.clone()) {
            return Ok(candidate);
        }
    }
    Err("D_ID duplicate name allocation exhausted".into())
}
