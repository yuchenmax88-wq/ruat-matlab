#![forbid(unsafe_code)]
mod pipeline;
pub use pipeline::{DirectPort, DirectWire, IGNORED, InspectNode, Inspection, import, inspect};
