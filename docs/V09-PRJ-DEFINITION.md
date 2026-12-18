# Bounded monolithic project-definition inspection

This Rust byte-slice inspection API recognizes one **unstable, observed XML layout**. It is not a full XML engine or MATLAB Project implementation. It does not open files, discover a companion, validate installed members, generate a native project, or launch a process. A separate namespaced .prj launcher marker is not a definition and is never followed.

- Input is limited to 8,192 original bytes, UTF-8/XML 1.0 characters, up to 12 element levels, 256 elements and 16 ordinary attributes per element. A UTF-8 BOM is allowed. The initial XML declaration must name version 1.0 and UTF-8, in declaration order. Quote style and XML whitespace may vary. Standalone and extra fields are not admitted. No other processing instruction, namespace/prefix, comment, DTD/declaration, entity reference, CDATA or non-whitespace element text is admitted.
- The root is exactly unnamespaced project with MetadataType="monolithic". Each child and attribute is checked against its exact recognized parent role. An observed attribute union is a vocabulary, not a universal schema or an expected occurrence count. Unknowns refuse without returning a partial census.
- The name is the unique explicit project/Info[@Location=ProjectData]/Info/@Name. The member census counts top and one-level nested file declarations and distinguishes a top record with a direct DIR_SIGNIFIER. A nested declaration requires that signifier on its parent. Metadata labels are not file records; neither file existence nor filesystem kind is checked.
- Entry types are only explicit Basic, StartUp and Shutdown at the exact entry Info path. They are declarations, not execution order or behavior. Duplicate attributes, duplicate known singleton roles and identical explicit Location identities repeated for the same declaration role within one parent refuse. No inferred identity or trusted declared-count field.
- Project-path declarations, project references and working folders are distinct. Their reference values are classified only as literal relative with/without parent escape, rooted/external-looking, or unclassified. No base/environment, canonicalization, percent decoding, symlink resolution or target checks. A lexical nonescape is **not** evidence that a path is safe or exists.
- Records carry zero-based, half-open source spans. Reference values remain opaque apart from their lexical class and byte span. No raw member paths, entry paths/payloads, reference strings, or callback strings are returned. The only returned text is the explicit project display name; the caller must treat it as untrusted data.

The tests use independently authored synthetic snippets, not foreign project source. The source vocabulary alone neither proves official specimen acceptance nor compatibility with any other layout.


## CLI: explicit monolithic definition only

`ruat prj-inspect-definition PROJECT.xml` reads exactly the specified regular
XML file. Pass the actual monolithic definition, not a launcher, directory or
linked descriptor. Final symbolic links are refused in the ordinary trusted
filesystem view. This is not an adversarial path-traversal or race sandbox.

Exit 0 emits a single `ruat-prj-definition-inspect/1` JSON line. It reports the
actual declaration census, an explicit project-name presence and byte span (not
the display-name text), and three lexical reference categories. Outside-root
and external-looking reference shapes are grouped; no fine semantic subtype
or safety per path is claimed. Exit 2 preserves the standard CLI error
envelope and adds a stable `diagnostic.code` and nullable zero-based
`byte_offset`. No caller path, reference path, expression or callback text is
echoed. The options do not include directory/companion discovery, import,
callback execution or an output file. A .prj launcher remains unprocessed.
