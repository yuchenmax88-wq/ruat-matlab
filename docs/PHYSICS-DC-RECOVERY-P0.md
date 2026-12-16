# Bounded independent-DC electrical recovery candidate

This is a new recovery line based on the exact published v0.7 source. It does not claim bit-identical reconstruction, inherit unpublished test results, or change the package version. Only this narrow native and library interface is introduced in this slice.

```text
ruat-physics 1
time 1e-5 s 0.005 s
ground G
node Supply
node Sense
voltage Drive Supply G 5 V
resistor R Supply Sense 1 kohm
capacitor C Sense G 1 uF 0 V
```

`ruat physics FILE [NEW_OUTPUT_DIR]` accepts fixed independent DC voltage sources, positive fixed resistances, and at most one capacitor and one inductor with stated oriented initial conditions. At least one independent storage state is required; zero-resistor lossless parallel LC is allowed when its constrained circuit is unique. With L's current prescribed, a real return path must exist through the other voltage-anchoring elements. There are no controlled sources, switches, AC sources, thermal coupling, sparse grid solver, or generic DAE behavior in this stage.

The assembler uses actual terminal incidence and one dense bounded nodal solve for affine DC, capacitor-voltage and inductor-current bases. Each authored branch uses from-to voltage and passive current; positive branch power is absorbed. RK4 advances actual state and the separate source-delivery and resistor-loss integrals. Grounded topology, normalized basis residuals, raw ideal voltage constraints, KCL, signed branch power, and the energy ledger are checked. A conservative maximum-step check uses the infinity-norm row bound of the state matrix in energy-scaled coordinates. It is a step admission guard, not an accuracy certificate for every possible network. Equal/contradictory ideal source paths, fixed capacitor voltage, floating nodes, and an inductor lacking a return or independent current are refused.

Limits: at most 32 non-reference nodes, 96 branches, 16 ideal DC sources, 64 KiB input, 100,001 time points, 1,000,000 audit rows and 24 MiB audit. The requested SI endpoint is retained, including a final shorter interval; decimal prefixes may round differently as in ordinary binary64 calculations. No automatic grid normalization is implied.

`result.json` uses status `unchecked` (exit 3) and names the variant and present storage branches; absent storage names are JSON null. `waveforms.csv` contains exactly `time_s,Vc_V,IL_A,IC_A,VL_V,E_source_J,E_resistor_J,E_capacitor_J,E_inductor_J,E_balance_J`. An absent storage branch contributes literal zero in its fixed columns, not a measurement. Energies in joules are aligned to the actual time grid; `E_balance` is delivered minus dissipated minus change in storage. `audit.csv` orders original nodes (including reference) and oriented branches deterministically at each time. It includes only actual devices. Output destinations are new-only in ordinary, non-hostile local directories; result.json is the completion marker. There is no remote or crash-recovery guarantee.

The exact published base is separate. New fixtures and execution evidence must validate this new candidate before any claims or release.
