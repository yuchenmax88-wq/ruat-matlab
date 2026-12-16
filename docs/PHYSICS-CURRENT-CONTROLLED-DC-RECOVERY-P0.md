# Bounded current-controlled resistive DC (recovery P0)

The existing new-only physics CLI accepts these case-sensitive seven-token declarations:

    current-controlled-current NAME OUT_FROM OUT_TO METER GAIN 1
    current-controlled-voltage NAME OUT_FROM OUT_TO METER RM ohm

The unit token is the literal 1 or lowercase ohm for the respective device, without aliases, prefixes or composite syntax. A finite signed gain or transresistance, including zero, is allowed. METER must be the label of an explicit current-sensor in the same document, before or after the controlled source. The current is the meter's signed physical zero-volt branch current, from its declared FROM to TO. A voltage observer, resistor, ordinary source, another controlled output or an absent label is not a current sensor. Reading a meter does not add a load, a return path or another sensor.

For a controlled current source, output current in the authored direction equals gain times the sensor current. It does not anchor voltage. For a controlled voltage source, output voltage FROM minus TO equals transresistance times sensor current. It adds a real voltage row and output branch-current unknown. Both are stamped into the same grounded linear modified nodal system. Physically connected feedback is allowed when the solution is unique. The rank check separately classifies provable non-uniqueness, inconsistent equations, and unresolved conditioning. Its stable name list identifies involved active branches, not a diagnosis that a particular listed branch is at fault.

The scope is a fixed grounded DC network with at least one positive resistor, ideal independent DC voltages, existing voltage-controlled sources, and current and high-impedance voltage sensors. Fixed switches, storage, sine sources and diodes are not supported in the same document as current controls. This is not a transient, nonlinear, or general DAE solver. Limits are 32 non-reference nodes, 96 authored branches and observations, 16 sensors and 16 combined active sources and current sensors. The 16 active limit includes current-output controlled sources.

The new JSON variant is current_controlled_dc with unchecked status and exit code 3 on a completed unreferenced run. The controls table records kind, exact meter identity and orientation, signed gain and unit. The physical audit retains every oriented branch voltage, current and passive power. A source can absorb or deliver; source delivery is minus the sum of signed active branch powers, compared against resistor heat and energy over the authored time grid. Meter zero voltage and zero power are reported only after the original physical constraints have been checked. A refusal does not publish an output folder.

Earlier stages refused every current-controlled statement. The canonical forms now enter the typed validation or solve path: an ordinary source cannot be used as the meter; a fixed-switch mixture still refuses; an explicitly metered CCCS may be accepted; and a metered CCVS inconsistent with an existing ideal voltage still refuses.
