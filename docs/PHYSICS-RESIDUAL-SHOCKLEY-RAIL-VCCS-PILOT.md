# Sparse backward Euler: a fixed-rail-sensed VCCS with RC–Shockley

This pilot is selected only by `analysis residual-be-sparse-rail-vccs` on
the first analysis line. The passive sparse and existing dense selectors
retain their previous scope and output. The new selector requires four
distinct nonground nodes, two independently grounded fixed bias rails,
one resistor from each rail to its junction, and exactly one each of a
capacitor, Shockley diode and VCCS. The latter three branches must run in
the *same* direction between the same two junctions. The VCCS senses the
two separate fixed rails, in diode-feed order. All other devices and
orientations are outside this pilot. Its accepted SI gain is
`2^-12 ..= 2^-3 S`; the absolute authored rail difference must be at
least `2^-10 V`. The prior resistor, source, capacitor, diode, time and
resource limits still apply.

```text
ruat-physics 1
analysis residual-be-sparse-rail-vccs
time .125 s .34375 s
ground GND
node P
node B
node N
node A
voltage Upper P GND 2 V
voltage Lower N GND 1 V
resistor RA P A 1 ohm
resistor RB B N 3 ohm
capacitor Cap A B .03125 F 0 V
diode D A B 2.5e-10 A .025 V
voltage-controlled-current Pump A B P N .03125 S
```

The shared terminal plan stamps all four output/sense coefficients into
the sparse affine seed and subsequent nonlinear Jacobians. A branch
current is evaluated from the *actual* rail potentials as
`Ig = gain * (V(P) - V(N))`; the control input draws no current. The four
contributions to the rows for A and B and columns for P and N are
`[+gain, -gain; -gain, +gain]`. The seven unknowns include the physical
rail potentials and ideal-source currents. There is no projected or
scalar solution and no fallback. At zero time the capacitor voltage is
held and its current is solved, not set to zero.

As a check, for the inclusive diode envelope and in exact arithmetic,
writing `v = V(A)-V(B)`, `delta = V(P)-V(N)`, and `R = RA+RB` gives the
reduced backward Euler relation
`v-vprev + (h/C)*((v-delta)/R + Id(v) + gain*delta) = 0`. Its derivative
is strictly positive. This is an explanatory check, not the runtime
algorithm or an endpoint exclusion certificate: no positive-time
physical no-root verdict is made for this variant. The authored
zero-time domain guard, bounded raw Newton proposals, finite-step hold,
actual residual, ground KCL and signed energy certification remain
mandatory. Inability to land a certified state is a numerical refusal.

The audit preserves the authored output arrow and absorbed branch power
`v*Ig`. The new waveform `E_controlled_delivered` and report field
`final_controlled_energy_j` instead accumulate **delivered** work
`-h*v*Ig`, separate from fixed-rail delivery. A negative total is not
clamped. The energy closure includes both inputs, initial and final
stored energy, resistor and diode energy, and backward Euler numerical
dissipation. Zero-time contributes no work. A failed run does not publish
a partially completed output directory.

Run `ruat physics rail.physics new-output` with a new destination.
Successful output is `unchecked` (exit 3), variant
`mixed_shockley_sparse_rail_vccs_residual_be`, solver
`terminal_residual_be_shockley_sparse_pivoted_newton`. Reported factor
statistics measure actual sparse work, not elapsed time, RAM or scaling.
The test-only `sparse_rail_vccs_newton_consumed_csr` observer records the
input, returned corrections and committed physical points for independent
comparison; its marker is `SHOCKLEY_SPARSE_RAIL_VCCS_BE`. This pilot does
not add dynamic feedback, other mixed topologies, general DAE support,
Windows validation, or MATLAB/performance equivalence.
