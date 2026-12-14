//! Recomputable, machine-readable v0.4 integration gate.
#[path = "../validation/v04.rs"]
mod suite;

use std::process::ExitCode;

fn main() -> ExitCode {
    match suite::evaluate() {
        Ok(report) => {
            println!("{}", report.json());
            if report.passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            println!(
                r#"{{"schema":1,"suite":"ruat-0.4-ideal-v1","status":"error","message":{}}}"#,
                ruat::report::quote(&e)
            );
            ExitCode::from(2)
        }
    }
}
