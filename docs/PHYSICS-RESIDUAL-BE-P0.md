# Bounded terminal-residual backward Euler

This is an additive development path for native `ruat physics INPUT [NEW_OUTPUT_DIR]`.
The first noncomment declaration after `ruat-physics 1` must be exactly
`analysis residual-be`. It does not change the legacy unmarked RC/RL/RLC,
`analysis dae-be`, `analysis sparse-dc`, or static controlled-source modes.

```text
ruat-physics 1
analysis residual-be
time 0.1 s 0.325 s
ground G
node S
node X
node Y
voltage Drive S G 1 V
resistor Feed S X 1 ohm
resistor Link X Y 1 ohm
resistor Sink Y G 1 ohm
capacitor Cap X G 1 F 0 V
voltage-controlled-current Gm Y G X G 0.5 S
```

The admitted family is grounded, with at least one positive resistor, one
capacitor, optional one inductor, at least one VCCS, and at most 16 combined
independent fixed ideal voltage sources and VCCS. A VCCS draws no sensing
current and provides no voltage reference path at its output or sense pins.
The example has y=x/4 and x' + (7/4)x = 1; it is not a fixed built-in circuit.

The terminal registry compiles distinct node-potential and branch-current
rows/columns once, with the declared ground excluded from unknown voltage.
Local R, independent V, C, L, and VCCS laws compile one affine residual and its
Jacobian. Initial and subsequent step frames use the same compiled plan and a
separate deterministic row-scaled dense linear solve. The initial rows hold
authored C voltage and optional L current; each later row uses the actual
interval, the preceding C voltage or L current, and the actual endpoint
current or voltage. There is no projection, hidden conductance, alternate
solver or retrospective output fit.

At the landed state the original stamp residual and original physical
relations are checked separately, including KCL at ground. Oriented branch
power is V(from)-V(to) times current from the first terminal to the second.
Independent and controlled source work retain separate signed right-endpoint
integrals. Resistor heat is direct RI². Discrete numerical dissipation from
the C/L increments is a separate energy, not resistor heat or a new device.

Outputs use `mixed_residual_be` / `unchecked` (exit 3), a signed physical
audit, typed control terminals and gain, and typed storage initialization.
The waveform includes both `E_source_delivered_J` (fixed independent voltage
sources only) and `E_controlled_delivered_J` (VCCS only). Absent L signals
are zero and the typed L record is null. A refused call does not publish an
output directory. Typical refusals name unsupported/floating topology, C
initial constraints, grounded singular systems at t0 or a numbered step,
uncertifiable time spacing and physically uncertified residuals.

This is not a general nonlinear, sparse or high-index DAE solver; not a
graphics or MATLAB compatibility change. Parser bounds remain 32 nonground
nodes and 96 authored parts. The analysis admits at most 8,192 intervals
and 100 million step-dimension-cubed units, alongside existing audit caps.
