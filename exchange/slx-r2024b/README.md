# Bounded R2024b SLX exchange

This standalone opt-in adapter accepts a fixed-step scalar Constant–Gain–Out1 chain within the verified R2024b profile. It does not execute MATLAB, resolve linked content, import arbitrary Simulink projects, or treat unknown blocks as runnable. The expected ConfigSet is identified by an SHA-256 fingerprint over its validated canonical event stream. The original configuration document and sample archive are not included. Code-bearing configuration fields and effective time/solver/I/O options are checked before the fingerprint comparison.

Run default source-only tests with `cargo test --locked --offline`. The authentic synthetic transport tests require a separately verified witness path in `RUAT_TRANSPORT_WITNESS` and the explicit `-- --ignored` test selection.
