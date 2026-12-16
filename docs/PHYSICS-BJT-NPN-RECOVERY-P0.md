# Bounded reciprocal Ebers–Moll NPN DC

The existing `ruat physics FILE [NEW_OUTPUT_DIR]` command can solve one
explicitly parameterized NPN in an ideal grounded-emitter circuit. The
base and collector each have their own positive feed resistor and
distinct external bias rail. Each rail has one ideal voltage constraint
to the declared reference. There are no other devices or nodes.

```text
ruat-physics 1
time 0.1 s 0.325 s
ground G
node Collector
node Base
node CollectorRail
node BaseRail
voltage CollectorBias CollectorRail G 3 V
voltage BaseBias BaseRail G 0.8 V
resistor CollectorFeed CollectorRail Collector 100 ohm
resistor BaseFeed BaseRail Base 2000 ohm
bjt-npn Q Collector Base G 1 pA 26 mV 0.99 1 0.5 1
```

The transistor grammar is `bjt-npn NAME COLLECTOR BASE EMITTER IS A_UNIT
NVT V_UNIT ALPHA_F 1 ALPHA_R 1`. Optional `max-iterations N` accepts a
canonical integer 1 through 64, with default 64. Saturation current
and effective voltage scale use direct ampere or volt tokens with
supported SI prefixes, within `[1e-18, 1e-5] A` and `[0.005, 0.1] V`.
Both alphas are in `[0.05, 0.999]`, with literal unit `1`. Each feed
resistor is in `[1, 1e9] Ω` and each rail magnitude at most 24 V.

Two transport currents use the same saturation current and independently
evaluated raw junction voltages. With `F = IS expm1(VBE/NVT)` and
`R = IS expm1(VBC/NVT)`, the signed currents into collector, base and
emitter are `F−R/αR`, `(1/αF−1)F+(1/αR−1)R`, and `R−F/αF`.
Both raw junction exponents must stay in `[−200, 40]`. A two-variable
damped analytic Newton solve starts at zero base and collector voltage
and checks both original external load lines. It does not substitute a
clipped trial, artificial conductance or an ideal switch. A provably
inadmissible junction interval and an exhausted iteration budget
produce different diagnostics.

The time declaration defines a reporting grid, not a transistor
transient. The result has variant `nonlinear_bjt_npn_dc` with status
unchecked (exit 3). The audit records physical nodes, then four
ordinary electrical branches, then separate collector, base and
emitter pin rows. Pin voltage is measured to reference and current is
positive into the device. The JSON lists the ordinary branches and the
typed three-terminal device separately. Original node and pin current
balances are checked. Source power is signed; resistor heat comes
directly from `R I²`; device power comes from the original signed pin
powers and is independently checked against the reciprocal law. The
power and energy traces account for semiconductor dissipation separately.

The operating-region label describes the raw signs of VBE and VBC.
An exactly zero junction has a boundary label; cutoff does not erase
leakage. This mode does not model temperature, reverse breakdown,
dynamic charge, switching, PNP, AC, diode combinations or general
nonlinear circuit topologies.
