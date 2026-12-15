use crate::report::quote;
use ruat::{
    Result,
    engineering_project::{Asset, EngineeringProject},
    graph::{GainParameter, Graph},
};
use std::ffi::OsString;

fn edit_blocker(project: &EngineeringProject) -> Option<&'static str> {
    if project.assets().get(Asset::Canvas).is_some() {
        Some("The project has an attached canvas. Gain properties are read-only here.")
    } else if project.assets().get(Asset::Reference).is_some() {
        Some("The project has a fixed comparison reference. Gain properties are read-only here.")
    } else {
        None
    }
}
fn property(item: &GainParameter) -> String {
    format!(
        r#"{{"id":{},"literal":{},"unit":{},"output_unit":{},"input_unit":{},"start_byte":{},"end_byte":{},"line":{},"column":{},"editable":{}}}"#,
        quote(&item.id),
        quote(&item.literal),
        quote(&item.unit),
        quote(&item.output),
        item.input.as_deref().map_or_else(|| "null".into(), quote),
        item.span.start,
        item.span.end,
        item.line,
        item.column,
        item.editable()
    )
}
fn reject(operation: &str, reason: &str) -> u8 {
    println!(
        r#"{{"schema":1,"operation":{},"status":"invalid","message":{}}}"#,
        quote(operation),
        quote(reason)
    );
    2
}

pub(super) fn execute(
    p: &EngineeringProject,
    action: &str,
    args: &[OsString],
    source: &str,
) -> Result<u8> {
    let operation = match (action, args) {
        ("session-gains", []) => "graph-gains",
        ("session-gain-edit", [_, _, _]) => "graph-gain-edit",
        _ => return Err("invalid gain properties request".into()),
    };
    if p.graph().is_none() || source.contains('\0') {
        return Ok(reject(
            operation,
            "Expected the source draft of a valid signal graph.",
        ));
    }
    let blocker = edit_blocker(p);
    if operation == "graph-gains" {
        match Graph::gain_parameters(source) {
            Ok(items) => {
                let items = items.iter().map(property).collect::<Vec<_>>().join(",");
                println!(
                    r#"{{"schema":1,"operation":"graph-gains","status":"ok","editable":{},"reason":{},"items":[{items}]}}"#,
                    blocker.is_none(),
                    blocker.map_or_else(|| "null".into(), quote)
                );
                return Ok(0);
            }
            Err(issue) => return Ok(reject(operation, &issue)),
        }
    }
    if let Some(reason) = blocker {
        return Ok(reject(operation, reason));
    }
    let [id, expected, replacement] = args else {
        return Err("invalid gain properties edit".into());
    };
    let (Some(id), Some(expected), Some(replacement)) =
        (id.to_str(), expected.to_str(), replacement.to_str())
    else {
        return Ok(reject(operation, "Invalid gain properties UTF-8 argument."));
    };
    match Graph::propose_gain_patch(source, id, expected, replacement) {
        Ok(patch) => {
            if let Err(error) = p.check_draft(&patch.source) {
                return Ok(reject(operation, &error.detail));
            }
            println!(
                r#"{{"schema":1,"operation":"graph-gain-edit","status":"ok","target":{},"replacement":{},"changed":{}}}"#,
                property(&patch.target),
                quote(&patch.replacement),
                patch.target.literal != patch.replacement
            );
            Ok(0)
        }
        Err(issue) => Ok(reject(operation, &issue)),
    }
}
