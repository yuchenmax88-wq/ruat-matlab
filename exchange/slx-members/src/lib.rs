//! Passive payload stage only. No archive recognition, OPC, XML, paths, or I/O.
//! Caller must validate one ZIP32 catalog (central/local fields, flags, unique
//! canonical names, metadata and disjoint regions) and pass one authorized batch.
//! Never use this function's success alone to accept a package or import a model.
#![forbid(unsafe_code)]

use miniz_oxide::inflate::{
    TINFLStatus,
    core::{DecompressorOxide, decompress, inflate_flags::*},
};
use std::ops::Range;

const ARCHIVE: usize = 1 << 20;
const PART: usize = 1 << 18;
const MEMBERS: usize = 64;
const RATIO: usize = 64;
const MEMBER_BLOCKS: usize = 128;
const TOTAL_BLOCKS: usize = 512;

/// Half-open byte offsets in the unchanged in-memory archive.
pub struct Member {
    pub body: Range<usize>,
    pub packed: usize,
    pub expanded: usize,
    pub method: u16,
    pub crc32: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    Limit,
    Method,
    Span,
    Length,
    Allocation,
    InvalidStream,
    Trailing,
    BlockLimit,
    Checksum,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    /// Zero-based position in the batch; None for a batch-wide refusal.
    pub member: Option<usize>,
    pub fault: Fault,
}

/// Returns all payloads in caller order, or no payloads. No partial callbacks.
pub fn decode_members(archive: &[u8], members: &[Member]) -> Result<Vec<Vec<u8>>, Error> {
    let batch = |fault| Error {
        member: None,
        fault,
    };
    if archive.is_empty() || archive.len() > ARCHIVE || !(1..=MEMBERS).contains(&members.len()) {
        return Err(batch(Fault::Limit));
    }
    let mut declared = 0usize;
    for (i, m) in members.iter().enumerate() {
        let at = |fault| Error {
            member: Some(i),
            fault,
        };
        let bytes = archive.get(m.body.clone()).ok_or_else(|| at(Fault::Span))?;
        if bytes.len() != m.packed {
            return Err(at(Fault::Length));
        }
        for prev in &members[..i] {
            let a = &prev.body;
            let b = &m.body;
            if a.start == b.start || (a.start < b.end && b.start < a.end) {
                return Err(at(Fault::Span));
            }
        }
        match m.method {
            0 if bytes.len() != m.expanded => return Err(at(Fault::Length)),
            8 if bytes.is_empty() => return Err(at(Fault::InvalidStream)),
            0 | 8 => {}
            _ => return Err(at(Fault::Method)),
        }
        // bytes.len() <= ARCHIVE, hence this multiply fits 32-bit usize.
        if m.expanded > PART || m.expanded > ARCHIVE - declared || m.expanded > RATIO * bytes.len()
        {
            return Err(at(Fault::Limit));
        }
        declared += m.expanded;
    }

    let mut payloads = Vec::new();
    payloads
        .try_reserve_exact(members.len())
        .map_err(|_| batch(Fault::Allocation))?;
    let mut blocks_left = TOTAL_BLOCKS;
    for (i, m) in members.iter().enumerate() {
        let at = |fault| Error {
            member: Some(i),
            fault,
        };
        let bytes = &archive[m.body.clone()];
        let mut out = Vec::new();
        out.try_reserve_exact(m.expanded)
            .map_err(|_| at(Fault::Allocation))?;
        if m.method == 0 {
            out.extend_from_slice(bytes);
        } else {
            out.resize(m.expanded, 0);
            inflate(bytes, &mut out, &mut blocks_left).map_err(at)?;
        }
        if crc32(&out) != m.crc32 {
            return Err(at(Fault::Checksum));
        }
        payloads.push(out);
    }
    Ok(payloads)
}

fn inflate(input: &[u8], out: &mut [u8], blocks_left: &mut usize) -> Result<(), Fault> {
    // No wrapped history, state deserialization, or continuation between members.
    const FLAGS: u32 = TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF | TINFL_FLAG_STOP_ON_BLOCK_BOUNDARY;
    let mut state = DecompressorOxide::default();
    let (mut read, mut written) = (0usize, 0usize);
    for _ in 0..MEMBER_BLOCKS {
        *blocks_left = blocks_left.checked_sub(1).ok_or(Fault::BlockLimit)?;
        let tail = &input[read..];
        let (status, used, made) = decompress(&mut state, tail, out, written, FLAGS);
        if used > tail.len() || made > out.len() - written {
            return Err(Fault::InvalidStream);
        }
        read += used;
        written += made;
        match status {
            // Even an empty fixed block needs 10 bits; at most 7 carry over.
            TINFLStatus::BlockBoundary if used > 0 && read < input.len() => continue,
            TINFLStatus::Done if used > 0 => {
                if read != input.len() {
                    return Err(Fault::Trailing);
                }
                if written != out.len() {
                    return Err(Fault::Length);
                }
                return Ok(());
            }
            _ => return Err(Fault::InvalidStream),
        }
    }
    Err(Fault::BlockLimit)
}

// ZIP uses reflected IEEE CRC-32, not an Adler checksum or authentication.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests;
