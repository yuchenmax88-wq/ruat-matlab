# Level 5 MAT exchange: uncompressed real binary64

RUAT treats foreign MAT files as inert array data. This standalone Level 5
path does not fall back to, or change, the MAT4 commands.

    ruat mat5 inspect data.mat
    ruat mat5 import data.mat new.ruws
    ruat mat5 import data.mat chosen.ruws A testdouble
    ruat mat5 export chosen.ruws roundtrip.mat testdouble A

The reader accepts classic Level 5 files with a valid 128-byte header and
plain miMATRIX elements. It accepts IEEE little- and big-endian data with
exactly two positive dimensions, mxDOUBLE_CLASS without attributes, and one
finite miDOUBLE real plane. Names use miINT8; lengths 1–4 may use a small data
element. The codec reads and writes MAT column-major ordering without
changing finite IEEE values or signed zeros. Inspect retains physical record
order and shows absolute tag offsets without showing values.

The descriptive header begins with “MATLAB 5.0 MAT-file”, uses printable
ASCII and optional trailing NUL fill, and has an absent subsystem offset
(eight zeros or eight historical spaces). The version word is 0x0100 in the
indicated byte order. These wire tags do not identify the generating
application or runtime version. The subset rejects compression, MAT v7.3 /
HDF5, empty or non-rank-2 arrays, complex, sparse, text, non-binary64 numeric
payloads, attributed arrays, and unsupported framing. It does not decompress
or evaluate foreign data.

Variable names are case-sensitive ASCII identifiers of 1–48 bytes. They
start with a letter and use letters, digits or underscores thereafter. The
twenty reserved names are: break, case, catch, classdef, continue, else,
elseif, end, for, function, global, if, otherwise, parfor, persistent,
return, spmd, switch, try, and while. Limits are 128 arrays, 100,000 scalars
per array, 200,000 total, 2 MiB per MAT file, and 6 MiB for native workspace
input/output. Padding in this subset must be zero.

Import validates the entire MAT file, including every unselected array, and
creates a new native workspace. Export parses the entire native workspace,
writes only admitted selected variables, and lists both the selected and
excluded names. Unsupported selected values cause refusal; use explicit names
to exclude them. Selectors must be distinct and present. Export is
deterministic (little-endian, sorted names, a fixed header, and small name
tags where possible). Native history is counted but never executed or
embedded. No command merges workspaces or overwrites an existing file.
Errors return exit 2 with a P_MAT5_* diagnostic and publish nothing.

This is not a claim of general MATLAB, compressed MAT, HDF5, script, or
Simulink compatibility.
