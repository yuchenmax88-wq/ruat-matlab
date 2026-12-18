# Shared terminal residual: bounded RC–Shockley backward Euler

Use the existing first analysis selector and ordinary authored device forms.
This variant requires exactly two distinct fixed rails, each referenced by its
own fixed ideal voltage source, and one resistor from each rail to a different
non-ground terminal of the capacitor and diode. The capacitor must join the
same unordered pair as the diode; each device keeps its authored orientation.
Reversing the diode alone changes its model relative to the circuit.

~~~text
ruat-physics 1
analysis residual-be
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
~~~

This slice accepts no further device, ground-only junction, controlled source,
AC source, event, inductor, clamp, or ideal-voltage cycle. The R/V arms must
independently connect to ground without counting the capacitor or diode.
Resistances must be in 1–1,000,000 ohm, bias magnitudes at most 24 V, and the
capacitor in 0.000001–1,000 F. The original diode form reuses its existing direct
current/voltage units, parameter bounds and optional canonical
max-iterations field (1–64, default 64). Its allowed inclusive oriented junction
bias is minus 200 to plus 40 times its voltage scale. There is no reverse
breakdown model, hidden conductance, clipping, projection, or fallback to the
standalone diode DC solver.

The actual initial and subsequent corrections use one typed terminal plan.
The Shockley current adds equal/opposite KCL contributions, with its analytic
two-terminal derivative in the same Jacobian consumed by the row-scaled dense
solve. Each accepted correction comes from the full original J times delta
equals minus F; line search only chooses a progressing in-domain proposal.
The authored initial capacitor voltage is a held physical row; later rows
use backward Euler at each actual landed interval, including the final clipped
interval. A monotone signed endpoint test can establish that no root lies in
the allowed bias interval. It is not a separate scalar solution, initializer,
projection or substitute for the Newton residual. Original raw terminal KCL
(including ground), fixed voltages, raw capacitor state/increments and signed
power are checked separately. At the initial sample, an authored nonzero
capacitor voltage must also retain its sign and be within half its authored
magnitude, so an unrepresentable initial difference is refused.

The new result is mixed_shockley_residual_be, with the
terminal_residual_be_shockley_newton solver and signed oriented node/branch
audit. Vc/Ic and Vd/Id are reported separately. The source-delivery integral
uses signed right-endpoint power; direct resistor heat, signed diode
voltage-times-current energy, capacitor storage, and backward Euler numerical
dissipation each have their own field. The one initial affine solve supplies
only a Newton starting vector. Linear solves, evaluated F/J pairs, accepted
Newton updates and rejected trial candidates are separate actual counts.
An unchecked successful simulation returns exit 3, not an automatic comparison
with a physical device. Named topology, domain, convergence, precision and
resource failures do not publish a partial result. The horizon is at most
60 seconds with 2,048 solved intervals, 8,192 shared linear solves and
65,536 real nonlinear F/J evaluations. This is not a generic nonlinear DAE,
sparse solver, arbitrary model library or MATLAB comparison.
