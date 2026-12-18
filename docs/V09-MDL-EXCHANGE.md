# Classic MDL inspection and one native import profile

```text
ruat model-exchange inspect INPUT.mdl
ruat model-exchange import INPUT.mdl NEW.ruaw
ruat workbench run NEW.ruaw NEW_OUTPUT_DIR
```

This is a classic UTF-8 brace-text reader, not a Simulink interpreter.
It does not consult installed MathWorks software, load model references,
restore variables, evaluate MATLAB expressions, execute callbacks, masks
or scripts, or infer a solver from opaque workspace state. It does not
read SLX, export MDL, or provide general Simulink interoperability.

Inspection returns either `supported` (within the narrowly reviewed native
projection) or `inspect_only` (well-formed input, never executable through
this adapter). It enumerates actual System blocks and Line/Branch leaves,
preserving authored names, observed ports, optional IDs, endpoints and
metadata locations. Default block templates are not live model blocks.
An issue has its original input span. Offsets use original UTF-8 bytes
`[start,end)`, including a BOM if present, with 1-based line/byte-column
and no BOM contribution to the first column. Execution-sensitive or
external metadata bodies are omitted from report values; their keys
and raw spans remain. LF and CRLF are accepted. The encoding, framing,
and source shape are validated in full before output.

The internal hand-authored import profile has one flat discrete
Constant→Gain→Scope chain, scalar finite literal double values, native-safe
names, direct one-based port 1 links, and explicit single-tasking
FixedStepDiscrete configuration selected through matching ConfigSet IDs.
It requires initial time zero, positive fixed period and an exactly
aligned finite stop with 1–1024 intervals. Constant and Scope periods
are explicit; the Gain inherits. A supported fixture uses a period of
0.25, end 0.75, constant 2 and gain −3. Nonfinite values, nonzero
underflow, expressions, alternate scheduling, branching, hierarchy and
extra operational settings are not approximated. An Inspect-only
model cannot be imported. A genuine older MathWorks sample may be
used for inert inspection; this does not constitute a verified run
of a Simulink-generated import.

The native archive contains only an existing checked Model and matching
Canvas; foreign callbacks, workspace bytes, paths and source metadata
are not embedded. The converter uses deterministic roles in signal order,
and the source-to-native mapping is in the report. Original authored
positions are report-only; the new Canvas uses its ordinary native grid.
It saves only a new destination through the existing sibling staged
new-only writer; no clobber or copy fallback. A separate native run of
the moved output reports unchecked exit 3 because the archive does not
contain an authored numerical reference. That run can be independently
compared to the four expected sample values of the internal hand fixture.

Bounds: 262,144 input bytes, 32,768 tokens, 4096 bytes per token/quoted
fragment, framing depth 32, 128 live blocks, 512 edge leaves, and 1 MiB
inspection report. Both commands refuse unsupported or malformed imports
without leaving supplied output files; `P_MDL_*` diagnostics distinguish
usage, input, encoding, format, syntax, structure, bounds, unsupported
content, native conversion and publication.
