use ruat::exchange::mlx_headers::{FILE_LIMIT, inspect_mlx};
use std::{
    fs,
    io::{self, Cursor, Read, Seek, SeekFrom},
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const MARKER: [u8; 20] = [1, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

struct Wire {
    bytes: Vec<u8>,
    central: usize,
    central2: usize,
    extra: usize,
    members: [(usize, usize); 2],
}

fn word(dst: &mut Vec<u8>, value: u16) {
    dst.extend(value.to_le_bytes());
}

fn long(dst: &mut Vec<u8>, value: u32) {
    dst.extend(value.to_le_bytes());
}

fn set16(dst: &mut [u8], at: usize, value: u16) {
    dst[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn set32(dst: &mut [u8], at: usize, value: u32) {
    dst[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn carrier(extra: &[u8]) -> Wire {
    let names: [&[u8]; 2] = [b"[Content_Types].xml", b"other/b.bin"];
    let mut out = Vec::new();
    let mut local = [0; 2];
    let mut spans = [(0, 0); 2];
    let mut extra_at = 0;
    for (i, name) in names.iter().enumerate() {
        local[i] = out.len();
        let ex = if i == 0 { extra } else { &[] };
        out.extend(b"PK\x03\x04");
        word(&mut out, if ex.is_empty() { 20 } else { 45 });
        word(&mut out, 0);
        word(&mut out, 8);
        word(&mut out, 0);
        word(&mut out, 0);
        long(&mut out, 0x0102_0304);
        long(&mut out, 3);
        long(&mut out, 9);
        word(&mut out, name.len() as u16);
        word(&mut out, ex.len() as u16);
        out.extend(*name);
        if i == 0 {
            extra_at = out.len();
        }
        out.extend(ex);
        let start = out.len();
        // Opaque authored bytes, intentionally not a valid ZIP member codec.
        out.extend(b"PAY");
        spans[i] = (start, out.len());
    }
    let central = out.len();
    let mut central2 = central;
    for (i, name) in names.iter().enumerate() {
        if i == 1 {
            central2 = out.len();
        }
        out.extend(b"PK\x01\x02");
        word(&mut out, 20);
        word(&mut out, 20);
        word(&mut out, 0);
        word(&mut out, 8);
        word(&mut out, 0);
        word(&mut out, 0);
        long(&mut out, 0x0102_0304);
        long(&mut out, 3);
        long(&mut out, 9);
        word(&mut out, name.len() as u16);
        for _ in 0..4 {
            word(&mut out, 0);
        }
        long(&mut out, 0);
        long(&mut out, local[i] as u32);
        out.extend(*name);
    }
    let sz = out.len() - central;
    out.extend(b"PK\x05\x06");
    word(&mut out, 0);
    word(&mut out, 0);
    word(&mut out, 2);
    word(&mut out, 2);
    long(&mut out, sz as u32);
    long(&mut out, central as u32);
    word(&mut out, 0);
    Wire {
        bytes: out,
        central,
        central2,
        extra: extra_at,
        members: spans,
    }
}

struct Spy {
    contents: Cursor<Vec<u8>>,
    reads: Vec<(u64, u64)>,
}
impl Read for Spy {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let pos = self.contents.position();
        let count = self.contents.read(dst)?;
        self.reads.push((pos, pos + count as u64));
        Ok(count)
    }
}
impl Seek for Spy {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        assert!(matches!(position, SeekFrom::Start(_)));
        self.contents.seek(position)
    }
}
fn spy(bytes: Vec<u8>) -> Spy {
    Spy {
        contents: Cursor::new(bytes),
        reads: Vec::new(),
    }
}
fn no_member_reads(reads: &[(u64, u64)], members: [(usize, usize); 2]) {
    assert!(!reads.is_empty());
    assert!(reads.iter().all(|&(a, b)| {
        a < b
            && members
                .iter()
                .all(|&(m0, m1)| b <= m0 as u64 || a >= m1 as u64)
    }));
}
fn refused(w: Wire, reason: &str) -> Vec<(u64, u64)> {
    let size = w.bytes.len() as u64;
    let mut reader = spy(w.bytes);
    assert_eq!(inspect_mlx(&mut reader, size).unwrap_err().reason, reason);
    no_member_reads(&reader.reads, w.members);
    reader.reads
}

#[test]
fn actual_read_boundary_covers_exact_headers_never_bodies() {
    for ex in [&[][..], MARKER.as_slice()] {
        let w = carrier(ex);
        let size = w.bytes.len();
        let mut reader = spy(w.bytes);
        let meta = inspect_mlx(&mut reader, size as u64).unwrap();
        no_member_reads(&reader.reads, w.members);
        assert_eq!(meta.entries.len(), 2);
        assert_eq!(meta.central_offset, w.central as u64);
        for (i, a) in meta.entries.iter().enumerate() {
            let range = w.members[i];
            assert_eq!(
                (a.member_start, a.member_end_exclusive),
                (range.0 as u64, range.1 as u64)
            );
            assert_eq!(a.header_crc32, 0x0102_0304);
        }
        assert_eq!(
            meta.entries[0].local_marker_offset,
            (!ex.is_empty()).then_some(w.extra as u64),
        );
        let mut seen = vec![false; size];
        for (a, b) in reader.reads {
            for touched in &mut seen[a as usize..b as usize] {
                assert!(!*touched, "unexpected overlap among actual read ranges");
                *touched = true;
            }
        }
        for (i, touched) in seen.into_iter().enumerate() {
            assert_eq!(
                touched,
                !w.members.iter().any(|&(a, b)| (a..b).contains(&i))
            );
        }
        assert!(meta.report().contains("\"metadata-only\""));
    }
}

#[test]
fn marker_and_local_central_precedence_comes_before_any_body_access() {
    let mut not_zero = MARKER;
    not_zero[4] = 0x10;
    refused(carrier(&not_zero), "zero_marker_payload");
    not_zero[4] = 0;
    not_zero[19] = 1;
    refused(carrier(&not_zero), "zero_marker_payload");
    refused(carrier(&MARKER[..19]), "marker_framing");
    refused(carrier(&MARKER[..3]), "marker_framing");
    refused(
        carrier(&[MARKER.as_slice(), &[1]].concat()),
        "marker_framing",
    );
    refused(carrier(&[MARKER, MARKER].concat()), "duplicate_marker");
    refused(
        carrier(&[MARKER.as_slice(), &[0x32, 0x7a, 1, 0, 0]].concat()),
        "extra_profile",
    );
    let mut w = carrier(&MARKER);
    set16(&mut w.bytes, 4, 20);
    refused(w, "marker_versions");
    let mut w = carrier(&MARKER);
    set16(&mut w.bytes, w.central + 6, 45);
    refused(w, "marker_versions");
    let mut w = carrier(&MARKER);
    set16(&mut w.bytes, w.central + 30, 20);
    refused(w, "central_extra_forbidden");
    let mut w = carrier(&MARKER);
    set16(&mut w.bytes, 6, 8);
    set16(&mut w.bytes, w.central + 8, 8);
    refused(w, "descriptor_forbidden");
    for offset in [14, 18, 22] {
        let mut w = carrier(&MARKER);
        set32(&mut w.bytes, offset, 6);
        refused(w, "local_central_mismatch");
    }
    let mut w = carrier(&MARKER);
    set32(&mut w.bytes, 18, u32::MAX);
    refused(w, "size_or_offset_sentinel");
    let mut w = carrier(&MARKER);
    set32(&mut w.bytes, w.central2 + 42, u32::MAX);
    refused(w, "size_or_offset_sentinel");
    let mut w = carrier(&MARKER);
    set32(&mut w.bytes, 18, 4);
    set32(&mut w.bytes, w.central + 20, 4);
    refused(w, "overlap_or_duplicate");
    let mut w = carrier(&MARKER);
    set32(&mut w.bytes, w.central2 + 42, 0);
    refused(w, "overlap_or_duplicate");
}

#[test]
fn footer_bounds_stop_before_unproved_offsets_no_back_scan() {
    let mut w = carrier(&MARKER);
    let end = w.bytes.len() - 22;
    set32(&mut w.bytes, end + 16, u32::MAX);
    assert_eq!(
        refused(w, "size_or_offset_sentinel"),
        [(end as u64, (end + 22) as u64)]
    );
    let mut w = carrier(&MARKER);
    let end = w.bytes.len() - 22;
    let hypothetical = w.members[0].0 as u32;
    set32(&mut w.bytes, end + 16, hypothetical);
    assert_eq!(
        refused(w, "zip64_or_trailing_metadata"),
        [(end as u64, (end + 22) as u64)]
    );
    let mut w = carrier(&MARKER);
    let end = w.bytes.len() - 22;
    set32(&mut w.bytes, end + 12, end as u32 - 1);
    set32(&mut w.bytes, end + 16, 1);
    assert_eq!(
        refused(w, "candidate_header_range"),
        [(end as u64, (end + 22) as u64)]
    );
    let w = carrier(&MARKER);
    let end = w.bytes.len() as u64;
    let mut reader = spy(w.bytes);
    assert_eq!(
        inspect_mlx(&mut reader, FILE_LIMIT + 1).unwrap_err().reason,
        "input_limit"
    );
    assert_eq!(
        inspect_mlx(&mut reader, 21).unwrap_err().reason,
        "eocd_candidate"
    );
    assert!(reader.reads.is_empty());
    reader.contents.get_mut().push(b'Z');
    assert_eq!(
        inspect_mlx(&mut reader, end + 1).unwrap_err().reason,
        "eocd_candidate"
    );
    assert_eq!(reader.reads, [(end - 21, end + 1)]);
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "ruat-mlx-headers-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn cli_explicit_only_no_import_publication_or_legacy_fallthrough() {
    let d = Scratch::new();
    let modeled = carrier(&MARKER).bytes;
    fs::write(d.0.join("modeled.mlx"), &modeled).unwrap();
    fs::write(d.0.join("renamed.mdl"), &modeled).unwrap();
    fs::write(d.0.join("modeled.slx"), &modeled).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ruat"))
            .current_dir(&d.0)
            .args(args)
            .output()
            .unwrap()
    };
    let reply = run(&["model-exchange", "inspect-mlx", "modeled.mlx"]);
    assert_eq!(reply.status.code(), Some(0));
    assert!(reply.stderr.is_empty());
    assert!(
        String::from_utf8(reply.stdout)
            .unwrap()
            .contains("\"operation\":\"inspect-mlx\"")
    );
    for (args, diagnostic) in [
        (
            &["model-exchange", "inspect", "renamed.mdl"][..],
            "P_MDL_FORMAT",
        ),
        (
            &["model-exchange", "inspect", "modeled.mlx"][..],
            "P_MDL_USAGE",
        ),
        (
            &["model-exchange", "import", "modeled.mlx", "new.ruaw"][..],
            "P_MDL_USAGE",
        ),
        (
            &["model-exchange", "inspect-mlx", "modeled.slx"][..],
            "P_MLX_USAGE",
        ),
        (
            &["model-exchange", "inspect-mlx", "missing.MLX"][..],
            "P_MLX_USAGE",
        ),
        (
            &["model-exchange", "inspect-mlx", "modeled.mlx", "new.ruaw"][..],
            "P_MLX_USAGE",
        ),
    ] {
        let reply = run(args);
        assert_eq!(reply.status.code(), Some(2));
        assert!(reply.stderr.is_empty());
        assert!(
            String::from_utf8(reply.stdout)
                .unwrap()
                .contains(diagnostic)
        );
    }
    assert_eq!(fs::read(d.0.join("modeled.mlx")).unwrap(), modeled);
    let mut names: Vec<_> = fs::read_dir(&d.0)
        .unwrap()
        .map(|x| x.unwrap().file_name())
        .collect();
    names.sort();
    let expected = ["modeled.mlx", "modeled.slx", "renamed.mdl"].map(std::ffi::OsString::from);
    assert_eq!(names.as_slice(), expected.as_slice());
}
