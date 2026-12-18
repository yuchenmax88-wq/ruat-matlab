# FIG R2024b v6 passive single-line XY extraction

This optional, dependency-free file exchange tool is not linked into RUAT's
default CLI, numerical core, or WebAssembly. It supports the observed passive
R2024b v6 single-line structure, not arbitrary FIG files. It never reconstructs
objects, runs callbacks, renders graphics, or writes files.

    cargo build --manifest-path exchange/fig-r2024b/Cargo.toml --offline --locked --release
    exchange/fig-r2024b/target/release/ruat-fig-r2024b project-xy --stdin < figure.fig

On success, stdout contains one JSON line with ordered binary64 word pairs
(16 lowercase hexadecimal digits each) and two half-open source byte spans.
Input is limited to 1 MiB. Refusals exit 2 with a fixed diagnostic on stderr
and no stdout. This interface does not offer editable graphic import.

Validation of this scope used authenticated MATLAB specimens and file mutations
on Linux. Private samples are not distributed. The Python acceptance runner in
tests takes an executable and the independently authenticated A/B samples.
Windows and release packaging require separate validation.
