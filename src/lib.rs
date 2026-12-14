//! RUAT phase 1. The engine has no file, network, or user interface dependencies.
mod catalog;
mod expression;
mod model;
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
