# Candidate: ideal voltage and current sensors in fixed DC circuits

In the bounded fixed-resistor DC mode, one or more explicitly named probes selects the instrumented_dc result. These are the two accepted declarations:

    voltage-sensor NAME PLUS MINUS
    current-sensor NAME FROM TO

A voltage sensor reads V(PLUS) minus V(MINUS). It is an ideal high-impedance observation: it draws no current, does not anchor either node, and cannot make a floating circuit solvable. It is not a physical branch. Its audit row has kind=sensor and exact zero current and power.

A current sensor is an explicit ideal zero-volt branch. Wire it in series by naming distinct nodes on either side. It adds an oriented current unknown and a true zero-voltage constraint to the same static modified nodal system. Its signed positive current flows FROM to TO, and its actual terminal drop is checked before reporting ideal zero branch voltage and power. It contributes to physical current balance and can make a real reference path through that branch. It does not create a current return from a floating island or choose an arbitrary branch current on a redundant ideal loop.

The supported network has at least one positive fixed resistor. Existing independent ideal DC voltage sources and the bounded VCVS/VCCS devices may coexist with probes. Limits remain 32 nonground nodes, 96 devices including both kinds of probes, 16 probes total, and 16 combined independent sources, controlled sources and current meters. A voltage observation does not count toward the active-source limit. Compatible non-unique, inconsistent and numerically ambiguous systems are refused without a shunt or a fallback.

With a valid input, the existing new-only CLI exports the same time plus six signed power/energy columns, along with a typed sensors table (kind, from, to, unit, value). At each time the audit orders IDs within node, physical branch, then high-impedance observation groups. Current meters remain in the physical branch table; voltage observations never appear there. Measured values are constant over the entered interval. The two checked power scalars and the existing controls metadata retain their meanings. The meter and observation have zero energy exchange.

No AC, capacitors, inductors, switching, current-controlled components, nonlinear devices, sampled feedback, or generalized dynamics are added here. Existing no-probe modes are unchanged. This is a restored-source candidate rather than a published feature or a claim of historical equivalence.
