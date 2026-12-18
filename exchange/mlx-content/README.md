# Optional offline Live Script code preview

This separate exchange adapter accepts one closed MLX producer profile. It lists
five ancillary members it did not decompress and prints the supported code
paragraph as inert JSON text. It does not run, edit, convert, or render a Live
Script; it does not decode stored outputs, images, or other paragraphs. The
reported half-open code span is in the expanded document member, not the ZIP
file. The existing core CLI, WASM and original MLX metadata path are unchanged.

```sh
cargo run --manifest-path exchange/mlx-content/Cargo.toml --locked --offline --release -- preview INPUT.mlx
```

The independent test additionally requires the separately sourced and pinned
real fixture and a derived manifest control, supplied through RUAT_MLX_TEST_DIR.
No donor binaries or source are shipped with this adapter.
