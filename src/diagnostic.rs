//! Nonbreaking adapters: preserve the original CLI text and exit statuses.
use crate::{Catalog, Model, Workspace, graph::Graph};

#[derive(Debug, PartialEq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub line: Option<usize>,
    pub detail: String,
}

impl Diagnostic {
    pub fn classify(detail: String) -> Self {
        // Classify fixed diagnostic prefixes, never the user's identifiers.
        let line = detail
            .strip_prefix("line ")
            .and_then(|rest| rest.split([' ', ':']).next()?.parse().ok());
        let mut message = if line.is_some() {
            detail.split_once(": ").map_or(detail.as_str(), |(_, m)| m)
        } else {
            detail.as_str()
        };
        if message.starts_with("G_BLOCK ") || message.starts_with("G_EVAL ") {
            message = message.split_once(": ").map_or(message, |(_, m)| m);
        }
        let prefix = |options: &[&str]| options.iter().any(|p| message.starts_with(p));
        let code = if prefix(&[
            "G_ID duplicate ",
            "G_DRIVER duplicate ",
            "duplicate ",
            "repeated rate ",
        ]) {
            "E_DUPLICATE"
        } else if prefix(&["non-finite ", "expected finite number", "need finite "]) {
            "E_FINITE"
        } else if prefix(&[
            "G_TYPE ",
            "unit ",
            "unknown unit ",
            "incompatible units",
            "invalid unit ",
            "empty or oversized unit",
            "addition/subtraction requires matching units",
        ]) {
            "E_UNIT_TYPE"
        } else if prefix(&["division by zero", "complex division by zero"]) {
            "E_DIV_ZERO"
        } else {
            "E_INPUT"
        };
        Self { code, line, detail }
    }
}
impl Model {
    pub fn checked(catalog: &Catalog, text: &str) -> Result<Self, Diagnostic> {
        Self::parse(catalog, text).map_err(Diagnostic::classify)
    }
}
impl Graph {
    pub fn checked(text: &str) -> Result<Self, Diagnostic> {
        Self::parse(text).map_err(Diagnostic::classify)
    }
}
impl Workspace {
    pub fn execute_checked(&mut self, text: &str) -> Result<(), Diagnostic> {
        self.eval(text).map(|_| ()).map_err(Diagnostic::classify)
    }
}

#[test]
fn identifier_substrings_never_override_the_error() {
    for name in ["finite", "unit", "duplicate", "outline"] {
        let g =
            format!("ruat-graph 1\ntime 1 1\nblock {name} constant V 1\nblock {name} constant V 2");
        let e = Graph::checked(&g).unwrap_err();
        assert_eq!((e.code, e.line), ("E_DUPLICATE", Some(4)));
        let g = format!(
            "ruat-graph 1\ntime 1 1\nblock {name} constant V 1\nblock y scope A\nwire {name} y"
        );
        let e = Graph::checked(&g).unwrap_err();
        assert_eq!((e.code, e.line), ("E_UNIT_TYPE", Some(5)));
    }
}
