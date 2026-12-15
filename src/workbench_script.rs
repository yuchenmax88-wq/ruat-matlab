//! Native Workbench's bounded, standalone RUAT script source adapter.
//! It never accepts a project, data path or executable as a run argument.
use super::{request_body, save_new};
use crate::console;
use ruat::{Result, Workspace};
use std::{ffi::OsString, path::Path};

const SOURCE: usize = 128 * 1024;
const COMPONENTS: usize = 4096;
const REPLY: usize = 256 * 1024;

fn script_source() -> Result<String> {
    let text = request_body(SOURCE)?;
    if text.contains('\0') {
        return Err("RUAT scripts may not contain NUL".into());
    }
    Ok(text)
}

pub(super) fn execute(action: &str, tail: &[OsString]) -> Result<u8> {
    match (action, tail) {
        ("session-script-run", []) => {
            let w = console::evaluate_script(Workspace::default(), &script_source()?)?;
            // Bound even pathological decimal rendering before building the
            // reply. General calc retains its existing larger output limits.
            let vars = w.variables();
            let components: usize = vars
                .values()
                .map(|v| {
                    let (r, c) = v.dims();
                    r * c * if v.imaginary().is_some() { 2 } else { 1 }
                })
                .sum();
            let names: usize = vars.keys().map(String::len).sum();
            if components > COMPONENTS || names > REPLY / 4 {
                return Err("desktop script output exceeds its display budget; use ruat calc for larger results".into());
            }
            let json = w.json();
            if json.len() + 1 > REPLY {
                return Err(
                    "desktop script output exceeds 256 KiB; use ruat calc for larger results"
                        .into(),
                );
            }
            println!("{json}");
            Ok(0)
        }
        ("session-script-save", [dest]) => {
            let dest = Path::new(dest);
            if !dest
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("m"))
            {
                return Err("RUAT script copy must use a new .m path".into());
            }
            let text = script_source()?;
            // Deliberately no syntax validation or evaluation on a draft save.
            save_new(dest, text.as_bytes())?;
            println!(
                r#"{{"schema":1,"status":"script_saved","bytes":{}}}"#,
                text.len()
            );
            Ok(0)
        }
        _ => Err("expected a standalone RUAT script run or one new .m path".into()),
    }
}
