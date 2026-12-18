//! RUAT. The engine has no file, network, or user interface dependencies.
mod array;
mod catalog;
pub mod control;
pub mod data;
pub mod diagnostic;
pub mod exchange;
pub mod graph;
pub mod graph_document;
pub mod limits;
pub mod ode;
pub mod physics;
mod signal;
mod sparse;
pub use sparse::{CgResult, CsrMatrix};
pub mod validation;
pub use signal::{Interpolation, Signal, Waveforms};
pub mod units;
pub use units::{Dimension, Unit};
mod database;
pub mod engineering_project;
mod expression;
mod matrix;
mod numeric;
pub use numeric::{Complex64, Numeric};
mod model;
mod project;
pub use database::{DATABASE_LIMIT, Database};
pub use project::{Axis, GridCase, PROJECT_LIMIT, Project};
mod workspace;
pub use matrix::Matrix;
pub use workspace::Workspace;
pub mod report;
mod solver;

pub use catalog::Catalog;
pub use model::Model;
pub use solver::{Check, Run, Trace};

pub type Result<T> = std::result::Result<T, String>;

fn number(word: &str) -> Result<f64> {
    word.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| format!("expected finite number, got {word}"))
}

fn identifier(name: &str) -> bool {
    name.len() <= 48
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Decimal with optional sign on the exponent. Leave dotted operators to the parser.
fn number_prefix(src: &str) -> (&str, &str) {
    let mut n = 0;
    for (i, b) in src.bytes().enumerate() {
        if b == b'.' && matches!(src.as_bytes().get(i + 1), Some(b'*' | b'/' | b'^' | b'\'')) {
            break;
        }
        if !(b.is_ascii_digit()
            || matches!(b, b'.' | b'e' | b'E')
            || (matches!(b, b'+' | b'-') && i > 0 && matches!(src.as_bytes()[i - 1], b'e' | b'E')))
        {
            break;
        }
        n += 1
    }
    src.split_at(n)
}
