# Candidate: bounded single-diode DC operating point

Exactly one diode may be authored in an otherwise fixed, grounded positive-resistor and ideal independent DC voltage-source network:

    diode NAME ANODE CATHODE IS UNIT_A NVT UNIT_V
    diode NAME ANODE CATHODE IS UNIT_A NVT UNIT_V max-iterations COUNT

Use A and V or one direct supported SI prefix (for example pA and mV), not composite unit expressions. IS is positive saturation current; NVT is the explicitly authored effective voltage scale, not a specified or inferred temperature. The optional Newton budget is a canonical decimal integer from 1 through 64 with no leading zero; the default is 64. A low legal budget may refuse a valid model instead of publishing an unchecked iterate.

The signed Shockley law is I = IS × expm1(V/NVT), where V = V(ANODE) − V(CATHODE) and positive I runs from anode to cathode. The accepted ranges are IS from 1e-18 to 1e-3 A, NVT from 0.005 to 0.15 V, each resistor from 1 to 1e6 ohm, and each ideal source voltage magnitude through 24 V. Both diode terminals must be independently part of the grounded linear background. A port fixed entirely by a path of ideal voltage sources is explicitly unsupported. The regular port-resistance range is 1e-6 through 32e6 ohm; the true diode operating bias must have V/NVT in [−200, 40]. Limits are inclusive, subject to checked binary64 arithmetic; an uncertain lifted point is refused rather than made to fit. This is not a reverse-breakdown or self-heating model.

The implementation factors the fixed linear network with two separate right-hand sides: the independent source bias and a unit current injection at the diode port. The resulting open-circuit voltage and port resistance define the original load-line residual. Damped Newton iterates that equation with its analytic derivative, checking a bounded sign bracket and tight absolute-plus-relative residual. Halving a trial step never changes a branch equation or adds conductance. A candidate point is lifted to the full network and checked against raw voltage differences, actual Shockley current, every node's current balance and signed physical power. No resistor substitutes for the diode and no gmin is used. Domain, constraint, singular source and Newton budget failures are distinct.

The existing new-only physics CLI reports nonlinear_diode_dc with unchecked status/exit 3, a typed diode table and a solver receipt. The full audit contains physical node and branch values. The power and energy traces separately expose source delivery, resistor RI² dissipation, diode VI dissipation and the signed balance. These powers are constant over the requested time grid; energy is the corresponding power times elapsed time. An authored zero horizon still retains the actual time-zero point.

The subset does not admit controlled sources, probes, switches, AC, stored energy, multiple diodes, transient junction behavior, or a general nonlinear solver. All previous no-diode modes retain their contracts. This source-only recovery candidate is not a released feature.
