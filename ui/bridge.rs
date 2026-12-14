//! Adapter for the optional offline build. No binary runtime dependencies.
//! JS only reads/writes the exchanged buffers between synchronous calls.
//! The three exports have unique ruat_ names in this standalone WASM module.
use ruat::{Catalog, Matrix, Model, Result, Workspace, report};
use std::cell::RefCell;
thread_local! {
    static BYTES:RefCell<Vec<u8>>=const{ RefCell::new(Vec::new()) };
}

fn compute(src: &str) -> Result<String> {
    let (source, csv) = src.split_once('\0').ok_or("missing input delimiter")?;
    let mut ws = Workspace::default();
    if !csv.is_empty() {
        ws.insert("data", Matrix::from_csv(csv)?)?
    }
    ws.eval(source)?;
    let mut model = "null".to_string();
    let mut waveform = "null".to_string();
    if ws.variables().contains_key("Rfit") {
        let mut db = Catalog::parse(include_str!("../data/catalog.tsv"))?;
        ws.bind(&mut db, "R1k", "Rfit")?;
        let run = Model::parse(&db, include_str!("../projects/rc.ruat"))?.run()?;
        model = report::json(&run);
        waveform = report::quote(&report::csv(&run));
    }
    Ok(format!(
        r#"{{"workspace":{},"simulation":{},"waveform":{}}}"#,
        ws.json(),
        model,
        waveform
    ))
}

// SAFETY: symbols are prefixed and the adapter is the sole exporter.
#[unsafe(no_mangle)]
pub extern "C" fn ruat_input(n: usize) -> usize {
    if n > 4 * 1024 * 1024 + 128 * 1024 + 1 {
        return 0;
    }
    BYTES.with_borrow_mut(|b| {
        b.resize(n, 0);
        b.as_mut_ptr() as usize
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ruat_compute() -> usize {
    BYTES.with_borrow_mut(|b| {
        let result = std::str::from_utf8(b)
            .map_err(|e| e.to_string())
            .and_then(compute)
            .unwrap_or_else(|e| format!(r#"{{"error":{}}}"#, report::quote(&e)));
        *b = result.into_bytes();
        b.as_ptr() as usize
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ruat_size() -> usize {
    BYTES.with_borrow(|b| b.len())
}
