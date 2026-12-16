# Opt-in sparse passive DC (v0.8 development scope)

Use the existing `ruat physics FILE [NEW_OUTPUT_DIR]` command. The first
noncomment declaration after `ruat-physics 1` must be exactly
`analysis sparse-dc`. A late, malformed or repeated mode declaration does
not select this mode. For example:

```text
ruat-physics 1
analysis sparse-dc
time 0.1 s 0.325 s
ground G
node Supply
node Out
voltage Drive Supply G 12 V
resistor Feed Supply Out 2 ohm
resistor Load Out G 4 ohm
```

This is a stationary network: positive fixed resistors and independent
ideal **constant voltage** sources. The required time declaration gives the
reporting grid and horizon, not a time integrator. It reports constant
power and signed energy at each requested endpoint. The inherited SI
units, 64 KiB deck and 1,024-byte line limits still apply. This specific
mode additionally bounds 1,024 non-reference nodes, 2,048 physical
branches, 64 authored ideal voltages, and 256 report samples. Ordinary
audit row and byte budgets remain in force. Other physics modes keep their
own limits.

Each ideal source constrains the signed voltage from its declared first
terminal to the second. The supported ideal constraints form a forest.
Dependent cycles are rejected as compatible but non-unique, inconsistent,
or numerically ambiguous; an ideal cycle is never supplied with invented
branch currents. Contract each forest to one affine potential. For a
resistor with conductance `g`, the node offsets yield a signed constant
drop `d` in addition to the component potential difference. Its quotient
stamp contributes `g b bᵀ` and `−g d b`. Every free component must have a
positive-resistor path to the grounded component. Consequently the reduced
real quadratic form is positive definite, without artificial conductance.

The quotient is constructed directly as CSR and solved by bounded
conjugate gradient on the quotient only. It never allocates a dense square
coefficient matrix or uses a dense fallback. An all-fixed network has no
quotient solve; a nonempty homogeneous quotient may take zero iterations.
Physical node voltages are lifted, resistor currents come from the actual
terminal differences, and ideal currents are recovered by physical
subtree balance. The original raw terminal voltage constraints and all
node KCL rows (including reference) are evaluated again against the
physical branch results. A small prescribed voltage that cannot be
represented by subtraction across very large node potentials can be
rejected. Signed source delivery is the negative of its passive branch
work. Resistor heat is calculated as `R I²`, independently of the signed
source sum; the power and integrated energy balances must close.

A successful result uses `sparse_dc`, status `unchecked` and exit 3 just
like the other unreferenced physical analyses. The new directory, when
requested, contains `result.json`, `waveforms.csv` and `audit.csv`. The
audit includes actual signed observations for every physical node and
branch at every reported time. Refusal publishes no result; existing
destinations are not overwritten.

The `solver` object records physical counts, the number of contracted
groups including the fixed group, quotient unknowns excluding it, raw
triplet stamps, and retained CSR entries (diagonal and both off-diagonal
triangles). `csr_index_bytes` is the native index width;
`csr_storage_bytes` counts the actual capacities of the three CSR
buffers, excluding products, work vectors, adjacency, temporary triplets,
audit export, allocator overhead and process memory. It is zero if no
matrix was built. `dense_f64_payload_bytes` only describes the hypothetical
dense coefficient payload; those bytes are not allocated. These metrics
do not report runtime or claim comparison with another solver.

Storage elements, sinusoidal or controlled sources, instruments, switches,
diodes, general sparse MNA/DAE, infeasible ideal-source cycles, and
performance comparisons are outside this mode.
