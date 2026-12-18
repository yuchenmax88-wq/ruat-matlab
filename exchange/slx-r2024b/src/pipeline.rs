#[path = "pipeline/auxiliary.rs"]
mod aux;
mod container;
mod native;
mod opc_token;
mod wire;
mod wire_expected;

#[cfg(test)]
mod tests;

use std::io::{Read, Seek};

// This is minted only after one carrier completes all structural and semantic checks.
struct CheckedChain {
    scalar: aux::ScalarSystem,
}
pub const IGNORED: [&str; 5] = [
    "metadata/coreProperties.xml",
    "metadata/mwcoreProperties.xml",
    "metadata/mwcorePropertiesExtension.xml",
    "simulink/ScheduleEditor.xml",
    "simulink/windowsInfo.xml",
];
fn wire(e: wire::Error) -> String {
    format!("P_SLX_{} {} {} at byte {}", e.class, e.part, e.reason, e.at)
}
fn auxiliary(e: aux::Reject<'_>) -> String {
    format!("P_SLX_PROFILE {} {}", e.part, e.reason)
}
fn checked_system(reader: &mut (impl Read + Seek), len: u64) -> Result<Vec<u8>, String> {
    let mut c = container::bind(reader, len).map_err(|e| e.to_string())?;
    let [types, root] = c.read_package().map_err(|e| e.to_string())?;
    let pkg = wire::check_package(&types, &root).map_err(wire)?;
    let [drels, crels, diagram, info, release] = c.read_links().map_err(|e| e.to_string())?;
    let _links = wire::check_link_tables(pkg, &drels, &crels).map_err(wire)?;
    // Match unique source-owner System Ref and active config bindings before reading target bodies.
    aux::diagram(&diagram).map_err(auxiliary)?;
    aux::config_info(&info).map_err(auxiliary)?;
    aux::release(&release).map_err(auxiliary)?;
    let [system, config, defaults, dictionary, schedule, interface] =
        c.read_model().map_err(|e| e.to_string())?;
    aux::config(&config).map_err(auxiliary)?;
    aux::defaults(&defaults).map_err(auxiliary)?;
    aux::dictionary(&dictionary).map_err(auxiliary)?;
    aux::schedule(&schedule).map_err(auxiliary)?;
    aux::interface(&interface).map_err(auxiliary)?;
    Ok(system)
}
pub fn import(reader: &mut (impl Read + Seek), len: u64) -> Result<String, String> {
    let system = checked_system(reader, len)?;
    let scalar = aux::scalar_system(&system).map_err(|reject| {
        // Explain only a refusal already made by the strict importer. A read-only
        // classification cannot authorize import or override any other failure.
        if reject.reason == "unexpected-model-affecting-record"
            && let Ok(report) = aux::inspect_system(&system)
            && report.wires.map(|wire| (wire.src.sid, wire.dst.sid)) == [(1, 2), (2, 3)]
            && let Some(block) = report.nodes.iter().find(|node| node.sid == 2 && !node.kind_supported)
        {
            return format!(
                "{}; unsupported-block SID={} name={} type={} in this profile; run ruat-slx-r2024b inspect INPUT.slx to view original connections",
                auxiliary(reject), block.sid, block.name, block.kind
            );
        }
        auxiliary(reject)
    })?;
    // The exact release, empty default-bearing/dictionary/scheduler profile, and static
    // port/interface profile above authorize the documented omitted Port=1 and
    // multiplication defaults for this scalar chain only. No runtime objects are restored.
    native::encode(&CheckedChain { scalar })
}

#[derive(Debug, Eq, PartialEq)]
pub struct Inspection {
    pub nodes: [InspectNode; 3],
    pub wires: [DirectWire; 2],
}
#[derive(Debug, Eq, PartialEq)]
pub struct InspectNode {
    pub sid: u32,
    pub name: String,
    pub kind: String,
    pub kind_supported: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectPort {
    pub sid: u32,
    pub port: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectWire {
    pub src: DirectPort,
    pub dst: DirectPort,
}

/// Strict read-only inspection of the approved scalar profile. No target is generated.
pub fn inspect(reader: &mut (impl Read + Seek), len: u64) -> Result<Inspection, String> {
    let system = checked_system(reader, len)?;
    aux::inspect_system(&system).map_err(|e| {
        if e.reason.starts_with("wire-") {
            format!("P_SLX_CONNECTIVITY {} {}", e.part, e.reason)
        } else {
            auxiliary(e)
        }
    })
}
