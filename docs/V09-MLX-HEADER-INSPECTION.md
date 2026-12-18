# MLX metadata-only header inspection

This private, modeled-only source slice adds one explicit operation:

~~~text
ruat model-exchange inspect-mlx INPUT.mlx
~~~

The lowercase suffix is a command contract, not archive detection. Old
model-exchange inspect/import are still classic MDL only; there is no format
inference, fallback, new SLX mode, import/export, or output-file argument. This
operation reports header metadata to stdout. It does not open XML, read or
inflate member bodies, evaluate any material, verify the content CRC, or
publish a native project. The numeric CRC is a recorded header word compared
with the other record's word.

## Accepted layout

- Single ordinary input, at most 131,072 bytes. A no-comment ZIP32 EOCD must
  be at the physical end, with zero disk numbers, matching entry counts,
  1–32 records, and exact contiguous central-to-EOCD framing. Actual ZIP64
  records/sentinels, descriptors, comments, duplicate/unsafe names, alias
  offsets, gaps, overlaps, and unregistered flag/method combinations are
  refused. Names have at most 255 ASCII bytes from letters, digits,
  period, hyphen, underscore, slash and brackets; empty, dot, dot-dot and
  ASCII case-folded duplicate paths are refused.
- Central names and local names agree byte-for-byte. Flags, method, both sizes,
  and the recorded CRC word also agree. Declare at most 131,072 expanded
  bytes for one member, 524,288 across the package, and a maximum declared
  expansion ratio of 64. No central extra fields are admitted.
- The sole local extra permitted in this specific mode is the complete
  20-byte frame 01 00 10 00 followed by sixteen zero bytes. It is
  accepted only with local version 45, central version 20, DEFLATE method
  8, and flags zero. It does not supply any size, offset or disk value.
  Duplicate tags, nonzero payload, any neighbor, or truncated frames are
  rejected. Unmarked entries follow this implementation's restricted
  ordinary ZIP32 header rules. The separate strict negative control never
  permits the frame.

## Read and result boundaries

The parser seeks to the fixed candidate EOCD at actual length minus 22; it
does not scan for signatures or read the file wholesale. It checks physical
bounds before reading central entries. Using their unique local offsets and
declared compressed sizes, it bounds each fixed local header first, then
requires the stated name and extra lengths to end at its inferred member
start. Local numbers cannot enlarge or redirect reads. All calls go through
one bounded Read + Seek seam, without buffering, decompression or XML.
Before a file is structurally proved, reads are probes of *candidate*
header ranges. A malicious, invalid archive can lie about where its bytes
belong; this is not a claim to know arbitrary malformed payload positions.
The modeled tests record actual reads and check disjointness against the
authored member intervals, including the malformed coordinate controls.

A success uses schema ruat-mlx-header-metadata/1 and status metadata-only.
Metadata has central_offset, central_bytes, eocd_offset, zip64_required
(always false for this subset), and entries in central wire order. Each
entry is ordered as:
1. name, local_offset, central_offset
2. local_version, central_version, method, flags
3. compressed_size, expanded_size, header_crc32_lower_hex
4. member_start, member_end_exclusive
5. local_marker_offset_or_null, marker_payload_length, marker_payload_hex_or_null

A source refusal returns the existing error envelope with P_MLX_HEADER,
a stable reason and a zero-based byte offset. Header reasons distinguish
size_or_offset_sentinel, descriptor_forbidden, central_extra_forbidden,
local_central_mismatch, zip64_or_trailing_metadata, overlap_or_duplicate,
unsafe_name, marker_versions, marker_framing, duplicate_marker,
extra_profile, and zero_marker_payload. P_MLX_USAGE is distinct from
opening-file P_MLX_IO. The unresolved official-file and independent ranged
acceptance gates are not implied by this source or its modeled tests.
