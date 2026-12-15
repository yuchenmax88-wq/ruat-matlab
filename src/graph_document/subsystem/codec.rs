//! Opt-in canonical byte codec for the checked one-layer subsystem probe.
//! The root and each definition own exactly one primitive draft. Neither
//! expanded graph text nor runtime state is stored. This is not a .ruaw API.

use super::{
    Alias, BORDER_LIMIT, BoundaryWire, DEFINITION_LIMIT, Definition, DefinitionId, Endpoint,
    INSTANCE_LIMIT, InstanceId, SubsystemDraft,
};
use crate::{
    Result,
    graph::{Kind, Port, declared_port},
    graph_document::{
        ConnectionId, DOCUMENT_LIMIT, GraphDocument, NodeId, PortId, PortSide, Position, WIRE_LIMIT,
    },
};
use std::collections::BTreeMap;

pub const MAGIC: &str = "ruat-graph-document 2";
pub const ENCODED_LIMIT: usize = DOCUMENT_LIMIT;
const RECORD_LIMIT: usize = 192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentGuid(pub [u8; 16]);

impl DocumentGuid {
    fn encode(self) -> String {
        use std::fmt::Write as _;
        let mut text = String::with_capacity(36);
        for (i, &byte) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                text.push('-');
            }
            let _ = write!(text, "{byte:02x}");
        }
        text
    }

    fn parse(text: &str) -> Result<Self> {
        if text.len() != 36 || !text.is_ascii() {
            return Err("H2_GUID invalid document identity".into());
        }
        let mut bytes = [0; 16];
        let mut start = 0;
        for (i, byte) in bytes.iter_mut().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                if text.as_bytes()[start] != b'-' {
                    return Err("H2_GUID invalid document identity".into());
                }
                start += 1;
            }
            let pair = &text[start..start + 2];
            if !pair.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                return Err("H2_GUID document identity must use lowercase hex".into());
            }
            *byte = u8::from_str_radix(pair, 16).map_err(|_| "H2_GUID invalid hex octet")?;
            start += 2;
        }
        if bytes == [0; 16] {
            return Err("H2_GUID nil document identity is not allowed".into());
        }
        Ok(Self(bytes))
    }
}

/// Exactly one structure plus its instance layout. Primitive positions live
/// inside their owner's GraphDocument. This ID is not an authorization token.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CanvasV2 {
    pub guid: DocumentGuid,
    pub draft: SubsystemDraft,
    pub instance_positions: BTreeMap<InstanceId, Position>,
}

impl CanvasV2 {
    /// Serialize only a checked graph; invalid v2 draft saving is unsupported.
    /// This performs no run, file write, or mutation.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check_layout()?;
        let bytes = self.render()?;
        self.check_graph()?;
        Ok(bytes)
    }

    /// Only canonical v2 UTF-8 is accepted. A future format gets a separate
    /// reader; it is not interpreted as v1 or as a partially usable v2.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > ENCODED_LIMIT {
            return Err("H2_LIMIT encoded canvas exceeds 384 KiB".into());
        }
        std::str::from_utf8(bytes).map_err(|_| "H2_UTF8 expected valid UTF-8")?;
        let mut read = Reader { left: bytes };
        if read.line()? != MAGIC {
            return Err("H2_VERSION expected ruat-graph-document 2".into());
        }
        let identity = read.fields()?;
        let ["canvas", id] = identity.as_slice() else {
            return Err("H2_RECORD expected canvas identity".into());
        };
        let guid = DocumentGuid::parse(id)?;

        let counts = read.fields()?;
        let ["counts", definitions, instances, boundary] = counts.as_slice() else {
            return Err("H2_RECORD expected counts".into());
        };
        let n_def = count(definitions, DEFINITION_LIMIT)?;
        let n_inst = count(instances, INSTANCE_LIMIT)?;
        let n_wire = count(boundary, WIRE_LIMIT)?;
        if n_def == 0 || n_inst == 0 {
            return Err("H2_COUNT expected a definition and an instance".into());
        }

        let root_record = read.fields()?;
        let ["root", span] = root_record.as_slice() else {
            return Err("H2_RECORD expected root byte span".into());
        };
        let root = read.primitive(span)?;
        let mut draft = SubsystemDraft {
            root,
            ..SubsystemDraft::default()
        };
        for _ in 0..n_def {
            let def_record = read.fields()?;
            let ["definition", id, span, inputs, outputs] = def_record.as_slice() else {
                return Err("H2_RECORD expected definition".into());
            };
            let id = DefinitionId(nonzero(id)?);
            if draft.definitions.contains_key(&id) {
                return Err("H2_ID duplicate definition ID".into());
            }
            let n_in = count(inputs, BORDER_LIMIT)?;
            let n_out = count(outputs, BORDER_LIMIT)?;
            if n_in == 0 || n_out == 0 {
                return Err("H2_COUNT each definition needs typed inputs and outputs".into());
            }
            let document = read.primitive(span)?;
            let inputs = read.aliases(&document, n_in, PortSide::Input)?;
            let outputs = read.aliases(&document, n_out, PortSide::Output)?;
            draft.definitions.insert(
                id,
                Definition {
                    document,
                    inputs,
                    outputs,
                },
            );
        }

        let mut instance_positions = BTreeMap::new();
        for _ in 0..n_inst {
            let instance = read.fields()?;
            let ["instance", id, def, x, y] = instance.as_slice() else {
                return Err("H2_RECORD expected instance and coordinates".into());
            };
            let id = InstanceId(nonzero(id)?);
            let definition = DefinitionId(nonzero(def)?);
            let position = Position {
                x: canonical_int(x)?,
                y: canonical_int(y)?,
            };
            if draft.instances.insert(id, definition).is_some() {
                return Err("H2_ID duplicate instance ID".into());
            }
            instance_positions.insert(id, position);
        }

        for _ in 0..n_wire {
            let wire = read.fields()?;
            let [
                "wire",
                id,
                from_owner,
                from_node,
                from_port,
                to_owner,
                to_node,
                to_port,
            ] = wire.as_slice()
            else {
                return Err("H2_RECORD expected owner-tagged wire".into());
            };
            let id = ConnectionId(nonzero(id)?);
            let from = endpoint(from_owner, from_node, from_port, PortSide::Output)?;
            let to = endpoint(to_owner, to_node, to_port, PortSide::Input)?;
            if draft
                .boundary
                .insert(id, BoundaryWire { from, to })
                .is_some()
            {
                return Err("H2_ID duplicate boundary wire ID".into());
            }
        }

        if read.line()? != "end" || !read.left.is_empty() {
            return Err("H2_RECORD expected end and no trailing bytes".into());
        }
        let canvas = Self {
            guid,
            draft,
            instance_positions,
        };
        canvas.check_layout()?;
        if canvas.render()?.as_slice() != bytes {
            return Err("H2_CANONICAL noncanonical record order or text".into());
        }
        canvas.check_graph()?;
        Ok(canvas)
    }

    fn check_layout(&self) -> Result<()> {
        if self.guid.0 == [0; 16] {
            return Err("H2_GUID nil document identity is not allowed".into());
        }
        if !(1..=DEFINITION_LIMIT).contains(&self.draft.definitions.len())
            || !(1..=INSTANCE_LIMIT).contains(&self.draft.instances.len())
            || self.draft.boundary.len() > WIRE_LIMIT
        {
            return Err("H2_COUNT collection count outside the v2 limit".into());
        }
        if !self
            .instance_positions
            .keys()
            .eq(self.draft.instances.keys())
        {
            return Err("H2_LAYOUT each instance needs exactly one owned position".into());
        }
        for position in self.instance_positions.values() {
            position.validate().map_err(|e| format!("H2_LAYOUT {e}"))?;
        }
        Ok(())
    }

    fn check_graph(&self) -> Result<()> {
        // Existing flatten/Graph::checked checks every logical wire and
        // remaining owner relation. Do not run the solver or cache its graph.
        self.draft.flatten().map_err(|e| format!("H2_MODEL {e}"))?;
        Ok(())
    }

    fn render(&self) -> Result<Vec<u8>> {
        let mut buffer = Vec::new();
        let d = &self.draft;
        record(&mut buffer, MAGIC)?;
        record(&mut buffer, &format!("canvas {}", self.guid.encode()))?;
        record(
            &mut buffer,
            &format!(
                "counts {} {} {}",
                d.definitions.len(),
                d.instances.len(),
                d.boundary.len()
            ),
        )?;
        let root = d.root.encode();
        record(&mut buffer, &format!("root {}", root.len()))?;
        append(&mut buffer, root.as_bytes())?;
        for (&key, def) in &d.definitions {
            if !(1..=BORDER_LIMIT).contains(&def.inputs.len())
                || !(1..=BORDER_LIMIT).contains(&def.outputs.len())
            {
                return Err("H2_COUNT each definition needs typed inputs and outputs".into());
            }
            let doc = def.document.encode();
            record(
                &mut buffer,
                &format!(
                    "definition {} {} {} {}",
                    key.0,
                    doc.len(),
                    def.inputs.len(),
                    def.outputs.len()
                ),
            )?;
            append(&mut buffer, doc.as_bytes())?;
            for (lane, aliases) in [("in", &def.inputs), ("out", &def.outputs)] {
                for (&key, alias) in aliases {
                    let shape = port_words(alias.port_type);
                    record(
                        &mut buffer,
                        &format!(
                            "{lane} {key} {} {} {shape}",
                            alias.local.node.0, alias.local.index
                        ),
                    )?;
                }
            }
        }
        for (&key, definition) in &d.instances {
            let pos = self.instance_positions[&key];
            record(
                &mut buffer,
                &format!("instance {} {} {} {}", key.0, definition.0, pos.x, pos.y),
            )?;
        }
        for (&key, wire) in &d.boundary {
            record(
                &mut buffer,
                &format!(
                    "wire {} {} {}",
                    key.0,
                    endpoint_word(wire.from),
                    endpoint_word(wire.to)
                ),
            )?;
        }
        record(&mut buffer, "end")?;
        Ok(buffer)
    }
}

fn endpoint_word(port: Endpoint) -> String {
    match port {
        Endpoint::Root(p) => format!("r {} {}", p.node.0, p.index),
        Endpoint::Instance { instance, port } => format!("i {} {port}", instance.0),
    }
}

fn endpoint(owner: &str, id: &str, index: &str, side: PortSide) -> Result<Endpoint> {
    let id = nonzero(id)?;
    let index = canonical_int(index)?;
    match owner {
        "r" => Ok(Endpoint::Root(PortId {
            node: NodeId(id),
            side,
            index,
        })),
        "i" => Ok(Endpoint::Instance {
            instance: InstanceId(id),
            port: index,
        }),
        _ => Err("H2_OWNER unsupported wire owner".into()),
    }
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Ordinary => "ordinary",
        Kind::AbsoluteTemperature => "absolute-temperature",
        Kind::Angle => "angle",
        Kind::AngularSpeed => "angular-speed",
        Kind::Frequency => "frequency",
        Kind::Boolean => "boolean",
    }
}

fn port_words(port: Port) -> String {
    use std::fmt::Write as _;
    let mut text = format!("{} {}", kind_word(port.kind), port.width);
    for exponent in port.dimension.exponents() {
        let _ = write!(&mut text, " {exponent}");
    }
    text
}

fn canonical_int<T: std::str::FromStr + std::fmt::Display>(text: &str) -> Result<T> {
    let parsed = text
        .parse::<T>()
        .map_err(|_| "H2_INTEGER invalid or out-of-range integer")?;
    if parsed.to_string() != text {
        return Err("H2_INTEGER noncanonical integer".into());
    }
    Ok(parsed)
}

fn nonzero(text: &str) -> Result<u32> {
    match canonical_int(text)? {
        0 => Err("H2_ID zero stable identity".into()),
        id => Ok(id),
    }
}

fn count(text: &str, max: usize) -> Result<usize> {
    let n = canonical_int(text)?;
    if n > max {
        return Err("H2_LIMIT declared count or byte span exceeds the limit".into());
    }
    Ok(n)
}

fn append(buffer: &mut Vec<u8>, bytes: &[u8]) -> Result<()> {
    if bytes.len() > ENCODED_LIMIT - buffer.len() {
        return Err("H2_LIMIT encoded canvas exceeds 384 KiB".into());
    }
    buffer.extend_from_slice(bytes);
    Ok(())
}

fn record(buffer: &mut Vec<u8>, line: &str) -> Result<()> {
    if !line.is_ascii() || line.len() > RECORD_LIMIT {
        return Err("H2_LIMIT header record outside ASCII or line limit".into());
    }
    append(buffer, line.as_bytes())?;
    append(buffer, b"\n")
}

struct Reader<'a> {
    left: &'a [u8],
}

impl<'a> Reader<'a> {
    fn line(&mut self) -> Result<&'a str> {
        let start = &self.left[..self.left.len().min(RECORD_LIMIT + 1)];
        let Some(n) = start.iter().position(|&b| b == b'\n') else {
            return Err(if start.len() > RECORD_LIMIT {
                "H2_LIMIT header record exceeds 192 bytes".into()
            } else {
                "H2_TRUNCATED missing header newline".into()
            });
        };
        let text = &self.left[..n];
        if !text.iter().all(|&b| matches!(b, b' '..=b'~')) {
            return Err("H2_RECORD expected printable ASCII header".into());
        }
        self.left = &self.left[n + 1..];
        std::str::from_utf8(text).map_err(|_| "H2_RECORD non-ASCII header".into())
    }

    fn fields(&mut self) -> Result<Vec<&'a str>> {
        let words: Vec<_> = self.line()?.split(' ').collect();
        if words.len() > 13 || words.iter().any(|w| w.is_empty()) {
            return Err("H2_RECORD invalid field count or spacing".into());
        }
        Ok(words)
    }

    fn primitive(&mut self, n: &str) -> Result<GraphDocument> {
        let n = count(n, DOCUMENT_LIMIT)?;
        let Some((packet, left)) = self.left.split_at_checked(n) else {
            return Err("H2_TRUNCATED primitive byte span exceeds remaining input".into());
        };
        self.left = left;
        let text =
            std::str::from_utf8(packet).map_err(|_| "H2_UTF8 owned primitive span splits UTF-8")?;
        let doc = GraphDocument::parse(text).map_err(|e| format!("H2_PRIMITIVE {e}"))?;
        if doc.encode().as_bytes() != packet {
            return Err("H2_CANONICAL noncanonical owned primitive".into());
        }
        Ok(doc)
    }

    fn aliases(
        &mut self,
        doc: &GraphDocument,
        count: usize,
        side: PortSide,
    ) -> Result<BTreeMap<u16, Alias>> {
        let marker = if side == PortSide::Input { "in" } else { "out" };
        let mut aliases = BTreeMap::new();
        for _ in 0..count {
            let words = self.fields()?;
            let [lane, key, node, index, kind, width, kg, m, s, a, k, mol, cd] = words.as_slice()
            else {
                return Err("H2_RECORD expected a typed alias with 7 SI exponents".into());
            };
            if *lane != marker {
                return Err("H2_ALIAS wrong border direction or record grouping".into());
            }
            let key = canonical_int(key)?;
            let local = PortId {
                node: NodeId(nonzero(node)?),
                side,
                index: canonical_int(index)?,
            };
            let primitive = doc
                .node(local.node)
                .ok_or("H2_ALIAS local node not owned by definition")?;
            let args: Vec<_> = primitive.args.iter().map(String::as_str).collect();
            let port = declared_port(
                &primitive.name,
                &primitive.kind,
                &primitive.unit,
                &args,
                side == PortSide::Output,
                usize::from(local.index),
            )
            .map_err(|e| format!("H2_ALIAS {e}"))?;
            let exponents = [
                canonical_int::<i16>(kg)?,
                canonical_int(m)?,
                canonical_int(s)?,
                canonical_int(a)?,
                canonical_int(k)?,
                canonical_int(mol)?,
                canonical_int(cd)?,
            ];
            if *kind != kind_word(port.kind)
                || canonical_int::<usize>(width)? != port.width
                || exponents != port.dimension.exponents()
            {
                return Err("H2_TYPE persisted border type differs from declared primitive".into());
            }
            if aliases
                .insert(
                    key,
                    Alias {
                        local,
                        port_type: port,
                    },
                )
                .is_some()
            {
                return Err("H2_ID duplicate alias ID on the same side".into());
            }
        }
        Ok(aliases)
    }
}
