# Candidate: bounded voltage-controlled DC branches

This isolated recovery stage adds two ideal components to the existing ruat-physics 1 candidate. A document with one or more of these components selects a separate static DC operating-point path:

    voltage-controlled-voltage NAME OUT_FROM OUT_TO CTRL_FROM CTRL_TO GAIN 1
    voltage-controlled-current NAME OUT_FROM OUT_TO CTRL_FROM CTRL_TO GM S

Names and terminals refer to the same physical nodes as the fixed resistor and ideal independent DC voltage source statements. Positive output current flows from OUT_FROM to OUT_TO, and the branch voltage is V(OUT_FROM) − V(OUT_TO). The sensed voltage is V(CTRL_FROM) − V(CTRL_TO). Input voltage sensing does not draw current or ground a node. Voltage gain is dimensionless (literal 1); current gain is in Siemens (direct prefixes such as mS are accepted). Signed and zero values are meaningful. Composite unit spellings are not accepted for gains.

The dedicated row-scaled modified nodal solve has an extra current unknown per independent or controlled voltage constraint. A controlled current branch stamps its signed current law directly in KCL. All voltages and currents are constant for the selected time horizon. The solver independently checks the original constructed equations, ideal voltage drop, physical branch current balance including the reference node, and signed power balance. Resistance loss is computed directly as RI²; sources that absorb power subtract from net delivery. Energy is the corresponding constant power times elapsed time.

The subset requires positive fixed resistors and explicit voltage reference paths through resistors and voltage output branches. A controlled current output or sense pair is never by itself a reference, even when a specific larger network might be mathematically soluble. Limits are 32 non-reference nodes, 96 total branches, and 16 active independent or controlled sources. A nonunique or inconsistent constraint system is refused when the bounded rank witness can distinguish it; numerically ambiguous failures are refused without naming an individual culprit. There is no substitute resistance, hidden reference path, or fallback solver.

The existing physics INPUT [NEW_OUTPUT_DIR] command keeps new-only publication and unchecked exit status. The variant is controlled_dc; the six power and energy traces use W and J alongside actual time in seconds. Full signed node and branch readings are in the standard physical audit; the result adds a typed controls map distinguishing vcvs and vccs and retaining the control terminal polarity and SI gain. The reported model has no storage. As before, the time grid can contain a very short final interval when a prefixed input conversion lands one binary64 unit away; this slice does not change time-grid policy.

This is not general DC or a dynamic DAE/AC solver. Current-controlled sources, AC or storage combinations with control elements, sensors, switches, nonlinear components, and distributed grids are not included. Existing no-control AC/DC modes keep their original entry points, solvers and output contracts. No historical-byte equivalence or release is asserted by this source.
