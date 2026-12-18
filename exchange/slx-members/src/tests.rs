use super::*;

fn entry(start: usize, packed: usize, expanded: usize, crc32: u32) -> Member {
    Member {
        body: start..start + packed,
        packed,
        expanded,
        method: 8,
        crc32,
    }
}

// Independent Python zlib.compressobj(6, DEFLATED, -15), flushed with
// Z_BLOCK between pieces and Z_FINISH after the last. CRCs from zlib.crc32.
const TWO: &[u8] = b"\x0a\x0a\x75\x0c\x01\x2c\x08\x88\x01";
const TEXT: &[u8] = b"\x33\x34\x32\x36\x31\x35\x33\xb7\xb0\x04\x00";

#[test]
fn mixed_batch_preserves_order_and_restarts_each_member() {
    let raw = [TWO, b"RUAT", TEXT, b"\x03\0"].concat();
    let records = [
        entry(13, 11, 9, 0xcbf4_3926),
        Member {
            method: 0,
            ..entry(9, 4, 4, 0xaf53_1fc7)
        },
        entry(0, 9, 8, 0x844c_9ddb),
        entry(24, 2, 0, 0),
    ];
    let out = decode_members(&raw, &records).unwrap();
    assert_eq!(
        out,
        [
            b"123456789".to_vec(),
            b"RUAT".to_vec(),
            b"RUATRUAT".to_vec(),
            vec![]
        ]
    );
}

#[test]
fn nonaligned_boundaries_charge_budget_and_keep_history() {
    // Three pieces of "ruat:" repeated 17, 30 and 17 times.
    let data = b"\x2a\x2a\x4d\x2c\xb1\x2a\xa2\x32\x01\xd0\xe0\x24\x00\xa3\x09\x01\x00";
    let mut out = [0; 320];
    let mut budget = 3;
    inflate(data, &mut out, &mut budget).unwrap();
    assert_eq!(out.as_slice(), b"ruat:".repeat(64));
    assert_eq!(budget, 0);
    assert_eq!(crc32(&out), 0x7639_728a);
    let mut short = 2;
    assert_eq!(
        inflate(data, &mut [0; 320], &mut short),
        Err(Fault::BlockLimit)
    );
    assert_eq!(short, 0);
}

#[test]
fn dynamic_block_and_stored_block_in_deflate() {
    let data = [
        0x4d, 0xcd, 0x3b, 0x0e, 0xc0, 0x20, 0x0c, 0x03, 0xd0, 0xab, 0x54, 0xbe, 0x40, 0xf9, 0xa6,
        0x20, 0xa5, 0x3e, 0x0d, 0x4b, 0x37, 0xee, 0x3f, 0x15, 0xc1, 0xe2, 0xf1, 0xc9, 0xb1, 0xe3,
        0xf3, 0xfa, 0xc6, 0x8b, 0x00, 0x06, 0xbf, 0x27, 0xfd, 0x30, 0x82, 0x51, 0x98, 0xc0, 0x22,
        0xcc, 0x60, 0x17, 0x96, 0x75, 0x6c, 0xe2, 0x0a, 0xa6, 0x2a, 0x36, 0x30, 0x6b, 0xfe, 0xac,
        0x35, 0xed, 0x37, 0xd0, 0x74, 0xbe, 0x83, 0x6d, 0x7f, 0xff, 0x01,
    ];
    let body: String = (0..10)
        .map(|i| format!("<p id=\"{i}\">{}</p>", i * i))
        .collect();
    let got = decode_members(&data, &[entry(0, 71, 156, 0x3987_b647)]).unwrap();
    assert_eq!(got[0], body.as_bytes());
    let stored = b"\x01\x04\x00\xfb\xffRUAT";
    assert_eq!(
        decode_members(stored, &[entry(0, 9, 4, 0xaf53_1fc7)]).unwrap()[0],
        b"RUAT"
    );
}

#[test]
fn no_prefix_suffix_or_concatenation() {
    for (raw, len, crc) in [(TEXT, 9, 0xcbf4_3926), (TWO, 8, 0x844c_9ddb)] {
        for end in 1..raw.len() {
            assert!(decode_members(&raw[..end], &[entry(0, end, len, crc)]).is_err());
        }
        for tail in [b"\0".as_slice(), TEXT] {
            let joined = [raw, tail].concat();
            let e = decode_members(&joined, &[entry(0, joined.len(), len, crc)]).unwrap_err();
            assert_eq!(e.fault, Fault::Trailing);
        }
        for wrong in [len - 1, len + 1] {
            assert!(decode_members(raw, &[entry(0, raw.len(), wrong, crc)]).is_err());
        }
    }
}

#[test]
fn preflight_all_spans_before_payloads() {
    let bad_crc = || entry(0, 11, 9, 0);
    let raw = [TEXT, TWO].concat();
    let pair = [bad_crc(), entry(11, 9, 8, 0x844c_9ddb)];
    let first = decode_members(&raw, &pair).unwrap_err();
    assert_eq!(first.fault, Fault::Checksum);
    let outside = entry(11, 10, 8, 0);
    let overlap = entry(10, 9, 8, 0);
    let wrong = Member {
        packed: 8,
        ..entry(11, 9, 8, 0)
    };
    let method = Member {
        method: 9,
        ..entry(11, 9, 8, 0)
    };
    let ratio = entry(11, 9, 9 * RATIO + 1, 0);
    for (m, fault) in [
        (outside, Fault::Span),
        (overlap, Fault::Span),
        (wrong, Fault::Length),
        (method, Fault::Method),
        (ratio, Fault::Limit),
    ] {
        let error = decode_members(&raw, &[bad_crc(), m]).unwrap_err();
        assert_eq!(
            error,
            Error {
                member: Some(1),
                fault
            }
        );
    }
}

#[test]
fn hard_limits_before_allocation() {
    let data = vec![0; 5 * 4096];
    let rows: Vec<_> = (0..5).map(|i| entry(i * 4096, 4096, PART, 0)).collect();
    let e = decode_members(&data, &rows).unwrap_err();
    assert_eq!(
        e,
        Error {
            member: Some(4),
            fault: Fault::Limit
        }
    );
    let oversized = entry(0, data.len(), PART + 1, 0);
    assert_eq!(
        decode_members(&data, &[oversized]).unwrap_err().fault,
        Fault::Limit
    );
    let many: Vec<_> = (0..=MEMBERS).map(|i| entry(i, 1, 1, 0)).collect();
    assert_eq!(decode_members(&data, &many).unwrap_err().member, None);
    assert!(decode_members(&vec![0; ARCHIVE + 1], &[entry(0, 1, 1, 0)]).is_err());
}
