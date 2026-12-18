# MAT Level 4 data exchange (P0)

This native CLI exchanges **data only**. It does not open MATLAB or Simulink
projects, evaluate imported history, run MATLAB syntax, change a live RUAT
workspace, or add a Canvas/desktop UI. New destinations are mandatory.

~~~text
ruat mat4 inspect FILE.mat
ruat mat4 import FILE.mat NEW.ruws [NAME ...]
ruat mat4 export FILE.ruws NEW.mat [NAME ...]
~~~

Extensions and names are case-sensitive. Inspect reports sorted names, shape,
real/complex kind and zero-based byte offsets, counts binary64 components across
both planes, and emits no payload values. Import/export accept optional exact
variable names in any order, reject unknown/invalid/repeated selectors, and
report sorted selected and excluded names. With no selectors all variables are
requested, rather than quietly skipping ineligible names. The entire MAT input
is parsed and checked even when only one variable was requested. Export parses
the complete native workspace and applies MAT name eligibility only to selected
variables. It reports the number of native history entries omitted; no history
is evaluated. Imported workspaces start with no history. Empty transfers are
not supported.

The names must start with an ASCII letter and continue with letters, digits or
underscore, at most 19 bytes. This subset refuses the 20 case-sensitive words
listed by [MathWorks iskeyword](https://www.mathworks.com/help/matlab/ref/iskeyword.html):
break, case, catch, classdef, continue, else, elseif, end, for, function, global,
if, otherwise, parfor, persistent, return, spmd, switch, try, while. A record has
exactly one trailing NUL after the name; there is no lossy renaming, normalization,
padding, or case folding.

Within the [MathWorks MAT-file format](https://www.mathworks.com/help/pdf_doc/matlab/matfile_format.pdf)
we accept only canonical Level 4 full numeric arrays: five signed 32-bit header
fields, positive rows and columns, and finite IEEE binary64 values. MOPT is 0
for little-endian or 1000 for big-endian; all records in a file must agree.
The real plane precedes the optional imaginary plane, each in column-major
order. RUAT converts to its row-major internal arrangement without changing
shape or any finite bits. Negative zero, subnormal values and an explicitly
present all-zero imaginary plane survive transfer. Output is canonical
little-endian, sorted by variable name. Other precision/storage classes,
text/sparse data, higher MAT levels, HDF5, nonfinite values, zero-dimensional
or empty arrays and mixed endian are not supported.

Bounds: 100,000 elements per plane; 200,000 binary64 components across real and
imaginary planes; 128 variables; 2 MiB per MAT file and 6 MiB per native
workspace. Existing outputs, including dangling links, are refused. The native
CLI uses the existing create-only, synced sibling staging and hard-link
publication; filesystems that cannot safely publish this way fail closed.
These operations are for ordinary stable local files, not concurrent mutation or
hostile sibling directories; there is no crash-durability guarantee for the
directory. Inputs are not rewritten.

A successful command returns one JSON record (ruat-mat4/1, status ok, exit 0).
The existing error envelope returns exit 2 and a P_MAT4_* diagnostic.
USAGE describes the command or extensions, IO input I/O, LIMIT resources,
FORMAT a non-MAT4 signature, STORAGE unsupported MOPT or mixed byte order,
FRAME incomplete records or invalid imaginary flags, SHAPE nonpositive
dimensions, NAME malformed or duplicate names, NONFINITE an unsupported
numeric component, SELECTION the requested subset, WORKSPACE an invalid
native snapshot, and DEST a safe-publication refusal.

For example, a MAT file containing equal-length numeric columns t and y
can be imported and passed to ordinary RUAT commands:

~~~text
ruat mat4 import signal.mat source.ruws t y
ruat resume source.ruws math.m plot-work
~~~

math.m is a separately authored **RUAT** script, not from the MAT file:

~~~text
scaled=2*y;
plotdata=t*[1 0]+scaled*[0 1];
~~~

For that exact two-input example, replace the example absolute path with your
actual absolute path. The existing scatter command does not accept a relative
CSV path.

~~~text
ruat scatter /absolute/path/plot-work/000_plotdata.csv comma no-header 1 2 1 1
ruat mat4 export plot-work/workspace.ruws scaled.mat t scaled
ruat mat4 import scaled.mat reopened.ruws
ruat resume reopened.ruws
~~~

The supported wire scope is defined here; this is not a claim of full MAT or
MATLAB interoperability or a measured comparison with MATLAB.
