# Fresh bounded time-domain sinusoid

The existing recovered DC input version adds exactly this explicit source:

```text
voltage-sine NAME FROM TO OFFSET V PEAK_AMPLITUDE V FREQUENCY UNIT PHASE UNIT
```

The oriented voltage is **offset + peak amplitude × sin(angular frequency × time + phase)**. Offset is always stated, even when zero. The positive amplitude is peak, not RMS; the offset envelope must be finite and distinguishable. Frequency is a simple Hz quantity (including SI prefixes) or literal `rad/s` and must be positive and no greater than 1 MHz in equivalent cyclic frequency. Phase is in literal `rad` or `deg` within one turn. Compound units such as `Hz*s/s` or unnamed `1/s` are not equivalent declarations. One sinusoidal ideal source and no other ideal voltage source are admitted.

The admitted circuit is a grounded positive-resistor-only network or a grounded topology with exactly one independent capacitor and one independent inductor, with or without positive resistors. The initial states are explicit in the ordinary device syntax. A capacitor fixed by the ideal source is not independent: initial disagreement at t=0 is a different refusal from agreement at t=0. Valid lossless, exactly resonant transients are solved in time, not by a singular or damped phasor substitute. No AC-only RC/RL, other source, switch, control, sensor, generic DAE or frequency sweep is included.

The existing MNA system is factored with one unit excitation basis. Source voltage scales that column at each actual RK4 substage and audit sample, not held between output ticks. The source must advance by no more than 0.05 radians over the longest represented step, in addition to the existing scaled passive dynamic gate. The ordinary time grid and its binary64 unit-conversion behavior are unchanged. Oriented branch voltage and current are reported with passive power (positive absorbed); delivered source work integrates negative source passive power. Resistor energy integrates direct RI²; neither it nor source work is computed from the energy defect. Original node/branch KCL, constraints, signed power and energy are checked.

The native output is `unchecked`, exit 3, with typed SI `excitation` (source label, offset, peak amplitude, cyclic and angular frequency, phase). `resistive_ac` emits six columns `time_s,Vs_V,Is_A,E_source_J,E_resistor_J,E_balance_J`. Here Vs/Is are exactly the authored source orientation. `dynamic_rlc_ac` retains the DC RLC ten-column waveform. The complete original physical audit and final branch metadata use the established shape for both AC modes. Existing DC dialect/output remains its own unchanged mode; these are fresh recovery candidates, not historical byte equivalence, MATLAB parity, or a performance claim.
