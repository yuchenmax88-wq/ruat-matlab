//! Opt-in, pure consistency boundary for an attached signal-graph canvas.
//! Legacy projects may still carry an opaque Canvas asset and run their Model.
use super::{Asset, EngineeringProject, MAX_BYTES, ModelKind, SourceAssets};
use crate::{
    Result,
    graph_document::{DraftDiagnostic, GraphDocument, subsystem::codec::CanvasV2},
};

/// The status of the stored canvas against the stored executable model.
/// Equivalence here is conservative canonical source equality, not a
/// judgment that two different source programs produce the same result.
#[derive(Debug, PartialEq)]
pub enum CanvasCheck {
    Absent,
    Matched,
    /// An unknown, malformed or oversized document; retain the original bytes.
    Opaque {
        reason: String,
    },
    /// The document structure is readable, but the strict graph is invalid.
    InvalidGraph(DraftDiagnostic),
    /// The document compiles, but cannot be matched to the stored model.
    Mismatch,
}

fn assess(canvas: &str, canonical_model: Option<&str>) -> CanvasCheck {
    let canvas = match GraphDocument::parse(canvas) {
        Ok(doc) => doc,
        Err(reason) => return CanvasCheck::Opaque { reason },
    };
    match canvas.export_graph() {
        Ok(executable) if Some(executable.as_str()) == canonical_model => CanvasCheck::Matched,
        Ok(_) => CanvasCheck::Mismatch,
        Err(issue) => CanvasCheck::InvalidGraph(issue),
    }
}

fn hierarchy_payload(canvas: &CanvasV2) -> Result<String> {
    let bytes = canvas
        .encode()
        .map_err(|e| format!("P_CANVAS_HIERARCHY {e}"))?;
    String::from_utf8(bytes).map_err(|_| "P_CANVAS_HIERARCHY internal UTF-8 invariant".into())
}

/// This is an activation test, not recognition of a valid document. Obvious
/// spelling/framing damage must not demote a typed document to opaque.
/// An unrelated legacy asset (including an older unknown "9" plus "next")
/// stays opaque. No content sniff can prove that every family marker was not
/// removed from a v1 envelope.
fn hierarchy_family(raw: &str) -> bool {
    let head = raw.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
    let mut lines = head.lines();
    let Some(first) = lines.next() else {
        return false;
    };
    let mut words = first.split_ascii_whitespace();
    if words.next() != Some("ruat-graph-document") {
        return false;
    }
    let number = words.next().unwrap_or_default();
    if number.trim_start_matches(['+', '-']).parse::<u32>() == Ok(2)
        || number.starts_with("2.")
        || number.starts_with("2-")
    {
        return true;
    }
    lines
        .filter(|line| !line.trim().is_empty())
        .take(2)
        .any(|line| {
            matches!(
                line.split_ascii_whitespace().next(),
                Some("canvas" | "counts" | "root" | "definition" | "instance")
            )
        })
}

fn canonical_model(source: &str, kind: ModelKind) -> Result<String> {
    if kind != ModelKind::Graph {
        return Err("P_CANVAS_MODEL a canvas requires a strict signal graph".into());
    }
    GraphDocument::import_graph(source)?
        .export_graph()
        .map_err(|issue| issue.to_string())
}

/// Any recognized v2-family payload must strictly decode and reproduce the
/// entire canonical executable model. An error is never a legacy fallback.
pub(super) fn validate_hierarchy(assets: &SourceAssets) -> Result<bool> {
    let Some(raw) = assets
        .get(Asset::Canvas)
        .filter(|raw| hierarchy_family(raw))
    else {
        return Ok(false);
    };
    let source = assets.get(Asset::Model).ok_or("missing model asset")?;
    let kind = ModelKind::detect(source)?;
    if kind != ModelKind::Graph {
        return Err(
            "P_CANVAS_HIERARCHY_MODEL a typed canvas requires a strict signal graph".into(),
        );
    }
    let doc = CanvasV2::decode(raw.as_bytes()).map_err(|e| format!("P_CANVAS_HIERARCHY {e}"))?;
    let projected = doc
        .draft
        .flatten()
        .map_err(|e| format!("P_CANVAS_HIERARCHY {e}"))?
        .source;
    // The writer stores exact canonical projection. An independently packed
    // Model may have harmless textual decoration; normalize only that case.
    if source != projected && canonical_model(source, kind)? != projected {
        return Err(
            "P_CANVAS_HIERARCHY_MISMATCH stored Model is not the typed canvas projection".into(),
        );
    }
    Ok(true)
}

impl EngineeringProject {
    fn canonical_canvas_model(&self) -> Result<String> {
        canonical_model(self.source(), self.kind())
    }

    /// Check an optional canvas without modifying, running or migrating the
    /// legacy archive. An unrepresentable strict model fails closed.
    pub fn canvas_check(&self) -> CanvasCheck {
        if self.hierarchy {
            // An immutable typed project already passed the shared ingress.
            return CanvasCheck::Matched;
        }
        let Some(attached) = self.assets().get(Asset::Canvas) else {
            return CanvasCheck::Absent;
        };
        assess(attached, self.canonical_canvas_model().ok().as_deref())
    }

    /// Create an engineering project only from a valid, complete canvas.
    /// Incomplete work stays a standalone, structurally valid canvas draft.
    pub fn from_canvas(canvas: &GraphDocument) -> Result<Self> {
        let executable = canvas.export_graph().map_err(|issue| issue.to_string())?;
        Self::assemble_canvas(SourceAssets::new(executable)?, canvas.encode())
    }

    /// Atomically construct an in-memory replacement for this archive.
    /// No files are written. Never silently replace an opaque, invalid or
    /// divergent attachment, even if reference detachment was authorized.
    pub fn with_canvas(&self, canvas: &GraphDocument, detach_reference: bool) -> Result<Self> {
        if self.hierarchy {
            return Err(
                "P_CANVAS_HIERARCHY_CLIENT cannot replace a typed hierarchy with a flat canvas"
                    .into(),
            );
        }
        let original = self.canonical_canvas_model()?;
        if let Some(attached) = self.assets().get(Asset::Canvas) {
            match assess(attached, Some(&original)) {
                CanvasCheck::Matched => {}
                CanvasCheck::Opaque { reason } => {
                    return Err(format!("P_CANVAS_OPAQUE {reason}"));
                }
                CanvasCheck::InvalidGraph(issue) => {
                    return Err(format!("P_CANVAS_INVALID_GRAPH {issue}"));
                }
                CanvasCheck::Mismatch => {
                    return Err("P_CANVAS_MISMATCH stored canvas and model differ".into());
                }
                CanvasCheck::Absent => unreachable!("an attached canvas was supplied"),
            }
        }

        let executable = canvas.export_graph().map_err(|issue| issue.to_string())?;
        // The projection deliberately has no coordinates, document IDs or
        // next-ID counters. A rename or even a changed numeric token is a
        // source change; matching waveforms don't preserve evidence.
        let changed = executable != original;
        if changed && self.reference.is_some() && !detach_reference {
            return Err("P_CANVAS_REFERENCE model edited: fixed reference must be explicitly detached or rebuilt".into());
        }
        let source = if changed {
            executable
        } else {
            self.source().to_owned()
        };
        let mut assets = SourceAssets::new(source)?;
        for (role, data) in self.assets().iter() {
            if matches!(role, Asset::Model | Asset::Canvas)
                || (changed && matches!(role, Asset::Reference | Asset::Evidence))
            {
                continue;
            }
            assets.insert(role, data.to_owned())?;
        }
        Self::assemble_canvas(assets, canvas.encode())
    }

    /// The only editable authority for a checked typed hierarchy. Readers
    /// needing a flat signal model may use source(), but may not edit it.
    pub fn hierarchy_source(&self) -> Option<&str> {
        if self.hierarchy {
            self.assets().get(Asset::Canvas)
        } else {
            None
        }
    }

    pub fn from_hierarchy(canvas: &CanvasV2) -> Result<Self> {
        let raw = hierarchy_payload(canvas)?;
        let model = canvas.draft.flatten()?.source;
        Self::assemble_canvas(SourceAssets::new(model)?, raw)
    }

    /// Update a checked hierarchy or explicitly attach one to a plain graph.
    /// Do not silently migrate a v1/opaque canvas, or adopt another GUID.
    /// The caller still needs a fresh destination for the eventual save.
    pub fn with_hierarchy(&self, canvas: &CanvasV2, detach_reference: bool) -> Result<Self> {
        let original = self.canonical_canvas_model()?;
        if self.assets().get(Asset::Canvas).is_some() {
            let prior = self
                .hierarchy_source()
                .ok_or("P_CANVAS_HIERARCHY_BASE cannot replace a legacy or opaque canvas")?;
            let prior = CanvasV2::decode(prior.as_bytes())
                .map_err(|e| format!("P_CANVAS_HIERARCHY {e}"))?;
            if prior.guid != canvas.guid {
                return Err(
                    "P_CANVAS_HIERARCHY_GUID cannot replace another hierarchy identity".into(),
                );
            }
        }
        let raw = hierarchy_payload(canvas)?;
        let model = canvas.draft.flatten()?.source;
        let changed = model != original;
        if changed && self.reference.is_some() && !detach_reference {
            return Err("P_CANVAS_REFERENCE model edited: fixed reference must be explicitly detached or rebuilt".into());
        }
        let source = if changed {
            model
        } else {
            self.source().to_owned()
        };
        let mut assets = SourceAssets::new(source)?;
        for (role, data) in self.assets().iter() {
            if matches!(role, Asset::Model | Asset::Canvas)
                || (changed && matches!(role, Asset::Reference | Asset::Evidence))
            {
                continue;
            }
            assets.insert(role, data.to_owned())?;
        }
        Self::assemble_canvas(assets, raw)
    }

    fn assemble_canvas(mut assets: SourceAssets, raw: String) -> Result<Self> {
        assets.insert(Asset::Canvas, raw)?;
        // Every asset was individually checked, but adding Canvas may cross
        // the aggregate limit. Match encode() without allocating the envelope.
        let size = super::HEADER.len()
            + 1
            + "end\n".len()
            + assets
                .iter()
                .map(|(role, data)| {
                    role.name().len() + data.len() + data.len().ilog10() as usize + 4
                })
                .sum::<usize>();
        if size > MAX_BYTES {
            return Err("project envelope exceeds byte limit with canvas".into());
        }
        Self::compile(assets)
    }
}
