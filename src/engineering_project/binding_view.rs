//! Read-only selected model inputs from the same compiled bindings as Run.
//! Never evaluates a model, reloads a catalog, or interprets provenance as proof.
use super::{Engine, EngineeringProject};
use crate::{Result, model::Binding, report::quote};

const INPUT_PAGE: usize = 32;
const SOURCE_LIMIT: usize = 1024;

fn input_row(input: &Binding) -> String {
    let text = |s: Option<&str>| s.map_or_else(|| "null".into(), quote);
    let provenance = input.provenance.as_ref();
    let review = provenance.map(|p| p.review.as_str());
    let audit = provenance.and_then(|p| p.audit.as_ref());
    let evidence = provenance.map(|p| p.review_evidence());
    let severity = match (review, evidence) {
        (Some("rejected"), _) => "blocked",
        (Some("pending"), _) | (Some("reviewed"), Some("missing")) => "caution",
        (Some("reviewed" | "demo"), _) => "notice",
        _ => "unknown",
    };
    let value = if (input.value != 0. && input.value.abs() < 1e-6) || input.value.abs() >= 1e12 {
        format!("{:e}", input.value)
    } else {
        input.value.to_string()
    };
    let source = (input.source.len() <= SOURCE_LIMIT).then_some(input.source.as_str());
    let source_state = if source.is_some() {
        "stored"
    } else {
        "omitted_limit"
    };
    format!(
        concat!(
            r#"{{"alias":{},"input":{},"record":{},"value":{},"unit":{},"source":{},"source_state":"{}","#,
            r#""conditions":{},"review":{},"severity":"{}","review_evidence":{},"reviewer":{},"evidence":{},"identity_verified":false}}"#
        ),
        quote(&input.name),
        quote(&input.id),
        text(provenance.map(|p| p.record.as_str())),
        quote(&value),
        quote(&input.unit),
        text(source),
        source_state,
        text(provenance.map(|p| p.conditions.as_str())),
        text(review),
        severity,
        text(evidence),
        text(audit.map(|(who, _)| who.as_str())),
        text(audit.map(|(_, why)| why.as_str())),
    )
}

impl EngineeringProject {
    /// A bounded, stable page of stored inputs for the current locked snapshot.
    /// Rows reflect model uses, so two aliases for one record stay distinct.
    pub fn binding_page(&self, offset: usize) -> Result<String> {
        let (origin, entries): (_, &[Binding]) = match &self.engine {
            Engine::Locked(project) => ("locked", project.bindings_for_inspection()),
            Engine::Legacy(model) => ("legacy-catalog", &model.bindings),
            Engine::Graph(_) => ("none", &[]),
        };
        let total = entries.len();
        if !offset.is_multiple_of(INPUT_PAGE) || offset != 0 && offset >= total {
            return Err("input page offset is outside the stored binding list".into());
        }
        let rows = entries
            .iter()
            .skip(offset)
            .take(INPUT_PAGE)
            .map(input_row)
            .collect::<Vec<_>>()
            .join(",");
        Ok(format!(
            r#"{{"schema":1,"operation":"binding-inspector","status":"ok","origin":"{origin}","offset":{offset},"limit":{INPUT_PAGE},"total":{total},"items":[{rows}]}}"#
        ))
    }
}
