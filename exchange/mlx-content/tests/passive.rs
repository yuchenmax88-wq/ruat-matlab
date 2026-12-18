use ruat::exchange::mlx_headers::inspect_mlx;
use ruat_mlx_content::preview;
use std::{
    fs,
    io::{self, Cursor, Read, Seek, SeekFrom},
    ops::Range,
    path::PathBuf,
};

struct Probe {
    cursor: Cursor<Vec<u8>>,
    reads: Vec<Range<usize>>,
}
impl Read for Probe {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let start = self.cursor.position() as usize;
        let n = self.cursor.read(b)?;
        if n != 0 {
            self.reads.push(start..start + n);
        }
        Ok(n)
    }
}
impl Seek for Probe {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        self.cursor.seek(p)
    }
}

#[test]
#[ignore = "requires the separately pinned real fixture and independent derived checks"]
fn real_profile_reads_exactly_three_bodies_and_checks_manifest_first() {
    let folder =
        PathBuf::from(std::env::var_os("RUAT_MLX_TEST_DIR").expect("private fixture folder"));
    for (file, allowed) in [("real.mlx", true), ("other-document-role.mlx", false)] {
        let bytes = fs::read(folder.join(file)).unwrap();
        let len = bytes.len() as u64;
        let m = inspect_mlx(&mut Cursor::new(&bytes), len).unwrap();
        let mut p = Probe {
            cursor: Cursor::new(bytes),
            reads: Vec::new(),
        };
        let out = preview(&mut p, len);
        assert_eq!(out.is_ok(), allowed, "{file}: {out:?}");
        for h in m.entries {
            let lo = h.member_start as usize;
            let hi = h.member_end_exclusive as usize;
            let n: usize = p
                .reads
                .iter()
                .map(|r| r.end.min(hi).saturating_sub(r.start.max(lo)))
                .sum();
            let should = matches!(h.name.as_str(), "[Content_Types].xml" | "_rels/.rels")
                || (allowed && h.name == "matlab/document.xml");
            assert_eq!(n, if should { hi - lo } else { 0 }, "{file}: {}", h.name);
        }
        if let Ok(result) = out {
            assert_eq!(result.code_span, 192..294);
            assert_eq!(
                result.code.as_bytes(),
                fs::read(folder.join("reference.bin")).unwrap()
            );
        }
    }
}
