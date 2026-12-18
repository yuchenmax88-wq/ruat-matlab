# Explicit direct-CSR pilot for the existing RC–Shockley case

Replace only the first analysis directive in the bounded RC–Shockley example
with `analysis residual-be-sparse`. All existing deck, orientation, time and
device constraints still apply: two grounded rails, two resistive feeder
arms, one capacitor and one Shockley diode across the same two nonground
junctions. No VCCS, CCVS, other controllers, additional storage or nonlinear
branches. A missing or unsupported device is refused, not routed elsewhere.
No existing `analysis residual-be`, `analysis sparse-dc`, or CLI argument
chooses this pilot automatically.

The initial affine hold solve accumulates its stamped matrix directly into
sparse rows and compacts them to CSR. Each iteration evaluates the same raw
terminal residual and analytic junction derivative in the same physical
axes; the genuinely sparse correction uses the full stamped CSR Jacobian
and the actual negative residual. No dense matrix or CG fallback is used in
this pilot. The established line search, domain restriction, step clipping,
initial hold, raw terminal/ground KCL, original signed power, direct heat,
stored energy and BE numerical dissipation checks are unchanged. An unsafe
or missing pivot in the nonlinear system is a numerical refusal, not a
physical singularity diagnosis.

Successful unchecked output remains exit 3 and uses
`mixed_shockley_sparse_residual_be` and
`terminal_residual_be_shockley_sparse_pivoted_newton`. Observed solve count
includes the initial affine seed and each actual Newton correction solve,
not each evaluation. The reported maximum unscaled nonzero count, peak live
factor slot count, total fill insertions, pivots and elimination work are
measured internal factor events; they do not measure RAM, time or scaling.
Existing time, step, solve, evaluation, audit and factor resource limits
still apply. A failed nonlinear run emits no partially committed output.

The tests cover the first strict dual-rail fixture and preserve a test-only
trace of actual unscaled CSR systems, returned corrections and accepted
steps. No universal nonlinear sparse DAE or performance claim follows
from this narrow topology. Nonlocal VCCS and sparse Newton are not combined
in this pilot.
