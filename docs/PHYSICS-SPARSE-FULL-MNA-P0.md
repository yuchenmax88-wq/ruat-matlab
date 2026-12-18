# Bounded sparse full MNA for static DC

A deck still starts with `ruat-physics 1`, with `analysis sparse-dc` its first
noncomment statement. Fixed resistors and independent DC voltage sources
alone still use the original passive forest-contraction/CG path. Only an
exact seven-token `current-controlled-voltage` statement selects this
extension. Other control sources, observations, AC, storage, switches and
nonlinear elements are not admitted.

```text
ruat-physics 1
analysis sparse-dc
time .125 s .34375 s
ground GND
node S
node X
node Y
node Z
voltage Drive S GND 1 V
resistor RA S X 2 ohm
current-sensor Meter X Y
resistor RB Y Z 2 ohm
current-controlled-voltage H Z GND Meter 1 ohm
```

Run `ruat physics INPUT [NEW_OUTPUT_DIR]`. This profile returns
`sparse_full_mna_dc`, `unchecked`, and exit 3; this means there was no authored
reference comparison, not that a reference test passed. Destinations are
new-only. A meter is a real oriented, zero-drop branch; a CCVS has its own
output branch and imposes `V(from)-V(to) = gain * I(meter)`. The meter must
refer to an actual named `current-sensor` (forward references allowed);
a signed or zero transresistance uses literal `ohm`. A current-sensor
statement alone does not select this extension. No connection or gauge
reference is added by a remote sense link.

The common component plan stamps separate terminal KCL and actual voltage
constraints. The immutable unscaled CSR is consumed by the sparse solver.
Rows have current (A) or constraint-voltage (V) meaning; coordinates are
node potentials (V) followed by signed branch currents (A), each group by
lexical physical name. Deterministic row pivots do not permute these columns.
Rows are normalized by a power of two from the coefficients, never the
right-hand side. A permitted pivot is no smaller than half the active
column maximum and must also meet a row-relative finite safety bound;
prefer the shortest eligible working row, then the larger pivot, then
the earlier physical row. Nonpivot slots are erased only for exact
numerical zero, not a threshold. There is no dense or CG fallback.
When an exact zero-row witness and its actual source/block arithmetic
can be certified, the diagnostic distinguishes incompatibility from
non-uniqueness. An unsafe or uncertified pivot does not prove singularity.

The accepted solution is checked again in the original units, including
reference-node balance, actual meter drop, CCVS controlled drop, independent
voltage constraints, raw signed branch VI and direct resistor RI². The
standard oriented physical audit preserves tiny raw meter voltage error
rather than projecting or overriding solved terminals. Fixed and controlled
source work are signed and separately reported from resistor heating; the
time grid only samples the same solved static state.

Limits: existing 64 KiB text, 1024 declared nonground nodes, 2048 combined
physical branches, 64 independent sources and 256 sampled times. This
extension additionally admits at most 256 meters, 256 CCVS devices, 1536
solver coordinates, 16,384 coefficients in the original CSR, 65,536 live
numerical matrix slots and 4,194,304 checked elimination work units. All
existing raw serialization limits remain in force. The reported logical
CSR bytes account for u32 row offsets and indices and f64 numerical values
only, excluding the RHS. Peak live nonzero count includes original CSR,
active working rows and retained factor rows, not vector capacity, index
and collection overhead, process RSS or total RAM. Fill means a new
nonzero slot that was absent before a row update; pivot reorders count
selecting a different original row than the first unused row. Elimination
work counts bounded coefficient visits/updates and candidate inspections,
not time, and is not a performance comparison.
