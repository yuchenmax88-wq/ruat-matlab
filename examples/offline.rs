//! Generate a single offline HTML workbench from the local Rust source.
use std::{fs, path::PathBuf, process::Command};

fn encode(bytes: &[u8]) -> String {
    let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::new();
    for row in bytes.chunks(3) {
        let x = (u32::from(row[0]) << 16)
            | (u32::from(*row.get(1).unwrap_or(&0)) << 8)
            | u32::from(*row.get(2).unwrap_or(&0));
        for j in 0..4 {
            output.push(if j > row.len() {
                '='
            } else {
                table[((x >> (18 - 6 * j)) & 63) as usize] as char
            });
        }
    }
    output
}
fn main() -> std::io::Result<()> {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    std::env::set_current_dir(&here)?;
    let target = "wasm32-unknown-unknown";
    let folder = "target/wasm32-unknown-unknown/release";
    if !Command::new("cargo")
        .args([
            "build",
            "--offline",
            "--locked",
            "--release",
            "--lib",
            "--target-dir",
            "target",
            "--target",
            target,
        ])
        .status()?
        .success()
    {
        return Err(std::io::Error::other(
            "install wasm32-unknown-unknown with rustup first",
        ));
    }
    let module = "target/ruat-workbench.wasm";
    if !Command::new("rustc")
        .args([
            "--edition=2024",
            "--target",
            target,
            "--crate-type",
            "cdylib",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=s",
            "-C",
            "strip=symbols",
            "--extern",
            &format!("ruat={folder}/libruat.rlib"),
            "ui/bridge.rs",
            "-o",
            module,
        ])
        .status()?
        .success()
    {
        return Err(std::io::Error::other("Wasm bridge did not build"));
    }
    let mut doc =
        fs::read_to_string("ui/workbench.html")?.replace("%%MODULE%%", &encode(&fs::read(module)?));
    let filter = fs::read_to_string("projects/filter.ruat")?;
    doc = doc
        .replace(
            "%%filter%%",
            &ruat::report::quote(&filter).replace('<', "\\u003c"),
        )
        .replace("%%version%%", env!("CARGO_PKG_VERSION"));
    for name in ["fit", "solve", "signal", "frequency", "sparse"] {
        let src = fs::read_to_string(format!("examples/{name}.m"))?;
        doc = doc.replace(
            &format!("%%{name}%%"),
            &ruat::report::quote(&src).replace('<', "\\u003c"),
        );
    }
    fs::write("target/RUAT.html", doc)?;
    println!("Built target/RUAT.html");
    Ok(())
}
