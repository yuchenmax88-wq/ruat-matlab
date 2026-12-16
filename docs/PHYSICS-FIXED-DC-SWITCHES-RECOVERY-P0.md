# Candidate: authored fixed-state ideal DC switches

In the bounded resistor-based static DC mode, a switch is declared as exactly five tokens:

    switch NAME FROM TO open
    switch NAME FROM TO closed

The literal state is fixed for the whole solve. From and to are distinct, named electrical terminals. Positive reported current flows from FROM to TO; positive voltage is V(FROM) minus V(TO).

- An open switch supplies no current or voltage constraint, creates no reference path, and has no MNA stamp. Its branch reports the solved oriented terminal voltage and exactly zero current and power.
- A closed switch adds an oriented branch-current unknown and an exact zero-volt equation to the existing static modified nodal system. Its raw solved terminal drop is checked before the reported branch voltage and power are set to exact zero. The physical signed branch current participates in current balance and reference connectivity. The node voltages are not overwritten.

The supported network contains at least one positive fixed resistor. Existing ideal independent DC sources, the bounded voltage-controlled sources, and ideal probes may coexist with the two fixed switch states. An open branch never counts toward the sixteen active devices; a closed branch counts alongside DC voltage sources, VCVS/VCCS and current meters. Limits remain 32 nonground nodes and 96 authored devices including probes, with at most 16 switch declarations and 16 probe declarations. Unsupported voltage couplings, storage and AC are refused instead of being approximated. Redundant ideal loops and contradictory sources are reported as non-unique or inconsistent when the existing validated rank witness can determine the difference. Floating nodes are not artificially grounded.

The existing new-only CLI reports the switched_dc candidate variant. It keeps the prior six signed power/energy traces and physical node/branch audit, along with controls and sensors maps (empty if absent) and authored switch state/from/to metadata. Both switch states are included as physical audit branches; neither exchanges power or energy. A switch that parallels a current meter is harmless when open and non-unique when closed. A prior example containing both a capacitor and an open switch remains rejected.

This adds no timed switching, event detection, device dynamics, contact or on-state resistance, numerical shunt, new DAE solver, nonlinear devices, or production release. All previous no-switch modes retain their prior contracts.
