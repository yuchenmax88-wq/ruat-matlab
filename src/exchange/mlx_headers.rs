//! Bounded ZIP32 header metadata for explicitly selected MLX inspection.
//!
//! This module owns no file-opening or format-discovery policy. On an unproved
//! layout, reads are attempts to read candidate headers, not claims about what
//! arbitrary malformed bytes contain. The validated geometry accounts for,
//! but must not read, the compressed member intervals.

use std::{
    fmt::{self, Write},
    io::{Read, Seek, SeekFrom},
};

use crate::report::quote;

pub const FILE_LIMIT: u64 = 128 * 1024;
const DECLARED_PART_LIMIT: u64 = 128 * 1024;
const DECLARED_TOTAL_LIMIT: u64 = 512 * 1024;
const MAX_PARTS: u16 = 32;
const RATIO_LIMIT: u64 = 64;
const NAME_LIMIT: u64 = 255;
// More than the allowed marker length so refused duplicate/neighbor/short
// frames can be distinguished without reading anything outside the extra span.
const LOCAL_EXTRA_DIAGNOSTIC_LIMIT: u64 = 64;
const READ_LIMIT: u16 = 1024;
const EOCD_BYTES: u64 = 22;
const CENTRAL_BYTES: u64 = 46;
const LOCAL_BYTES: u64 = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Refusal {
    pub reason: &'static str,
    pub offset: u64,
}
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P_MLX_HEADER {} at byte {}", self.reason, self.offset)
    }
}
type HeaderResult<T> = std::result::Result<T, Refusal>;

fn refusal(reason: &'static str, offset: u64) -> Refusal {
    Refusal { reason, offset }
}

#[derive(Clone, Copy)]
enum Policy {
    ExplicitMlx,
    // This is a baseline negative control, not a new SLX CLI or a claim that
    // the accepted source already owns a generic ZIP reader.
    #[cfg(test)]
    StrictControl,
}
impl Policy {
    fn permits_mlx_marker(self) -> bool {
        matches!(self, Self::ExplicitMlx)
    }
}

struct Ranges<'a, R> {
    reader: &'a mut R,
    length: u64,
    requested: u64,
    requests: u16,
}

impl<R: Read + Seek> Ranges<'_, R> {
    fn bytes(&mut self, at: u64, ceiling: u64, buf: &mut [u8]) -> HeaderResult<()> {
        let count = buf.len() as u64;
        let end = at
            .checked_add(count)
            .filter(|&end| end <= ceiling && end <= self.length)
            .ok_or_else(|| refusal("candidate_header_range", at))?;
        if at == end {
            return Ok(());
        }
        if self.requests == READ_LIMIT || count > FILE_LIMIT - self.requested {
            return Err(refusal("input_limit", at));
        }
        self.requests += 1;
        self.requested += count;
        let landed = self
            .reader
            .seek(SeekFrom::Start(at))
            .map_err(|_| refusal("metadata_io", at))?;
        if landed != at {
            return Err(refusal("metadata_io", at));
        }
        self.reader
            .read_exact(buf)
            .map_err(|_| refusal("metadata_io", at))
    }
}

fn u16_at(raw: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([raw[at], raw[at + 1]])
}

fn u32_at(raw: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Fields {
    version: u16,
    flags: u16,
    method: u16,
    crc: u32,
    compressed: u32,
    expanded: u32,
}
impl Fields {
    fn read(raw: &[u8], from: usize) -> Self {
        Self {
            version: u16_at(raw, from),
            flags: u16_at(raw, from + 2),
            method: u16_at(raw, from + 4),
            crc: u32_at(raw, from + 10),
            compressed: u32_at(raw, from + 14),
            expanded: u32_at(raw, from + 18),
        }
    }
    fn size_sentinel(self) -> bool {
        self.compressed == u32::MAX || self.expanded == u32::MAX
    }
    fn matches_other_record(self, other: Self) -> bool {
        self.flags == other.flags
            && self.method == other.method
            && self.crc == other.crc
            && self.compressed == other.compressed
            && self.expanded == other.expanded
    }
}

#[derive(Debug)]
struct Record {
    name: String,
    local: u64,
    central: u64,
    values: Fields,
}

#[derive(Debug)]
pub struct Member {
    pub name: String,
    pub local_offset: u64,
    pub central_offset: u64,
    pub local_version: u16,
    pub central_version: u16,
    pub method: u16,
    pub flags: u16,
    pub compressed_size: u32,
    pub expanded_size: u32,
    /// Raw recorded word, agreed between headers. Not a content checksum.
    pub header_crc32: u32,
    pub member_start: u64,
    pub member_end_exclusive: u64,
    pub local_marker_offset: Option<u64>,
}

#[derive(Debug)]
pub struct Metadata {
    pub central_offset: u64,
    pub central_bytes: u64,
    pub eocd_offset: u64,
    /// Central-directory wire order, not local-member order.
    pub entries: Vec<Member>,
}
impl Metadata {
    pub fn report(&self) -> String {
        let mut out = format!(
            "{{\"schema\":\"ruat-mlx-header-metadata/1\",\"operation\":\"inspect-mlx\",\"status\":\"metadata-only\",\"metadata\":{{\"central_offset\":{},\"central_bytes\":{},\"eocd_offset\":{},\"zip64_required\":false,\"entries\":[",
            self.central_offset, self.central_bytes, self.eocd_offset
        );
        for (idx, m) in self.entries.iter().enumerate() {
            if idx != 0 {
                out.push(',');
            }
            let (marker, marker_len, marker_hex) = match m.local_marker_offset {
                None => ("null".into(), 0, "null"),
                Some(at) => (at.to_string(), 16, "\"00000000000000000000000000000000\""),
            };
            write!(
                out,
                "[{},{},{},{},{},{},{},{},{},\"{:08x}\",{},{},{},{},{}]",
                quote(&m.name),
                m.local_offset,
                m.central_offset,
                m.local_version,
                m.central_version,
                m.method,
                m.flags,
                m.compressed_size,
                m.expanded_size,
                m.header_crc32,
                m.member_start,
                m.member_end_exclusive,
                marker,
                marker_len,
                marker_hex,
            )
            .expect("writing to String");
        }
        out.push_str("]}}");
        out
    }
}

fn safe_name(raw: &[u8], at: u64) -> HeaderResult<String> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"-._/[]".contains(&b);
    if raw.is_empty()
        || !raw.iter().copied().all(allowed)
        || raw
            .split(|&b| b == b'/')
            .any(|p| p.is_empty() || p == b"." || p == b"..")
    {
        return Err(refusal("unsafe_name", at));
    }
    String::from_utf8(raw.to_vec()).map_err(|_| refusal("unsafe_name", at))
}

/// Read only the selected MLX header profile through the same actual unbuffered
/// Read+Seek boundary in production and in counted-read tests. The caller must
/// pass the length of the already opened regular file, not an archive field.
pub fn inspect_mlx<R: Read + Seek>(reader: &mut R, length: u64) -> HeaderResult<Metadata> {
    inspect(reader, length, Policy::ExplicitMlx)
}

fn inspect<R: Read + Seek>(reader: &mut R, length: u64, policy: Policy) -> HeaderResult<Metadata> {
    if length > FILE_LIMIT {
        return Err(refusal("input_limit", 0));
    }
    let eocd = length
        .checked_sub(EOCD_BYTES)
        .ok_or_else(|| refusal("eocd_candidate", 0))?;
    let mut io = Ranges {
        reader,
        length,
        requested: 0,
        requests: 0,
    };
    let (central, size, count) = footer(&mut io, eocd)?;
    let records = directory(&mut io, central, eocd, count)?;
    // There is no search or alignment fallback. A valid opt-in profile fully
    // partitions the prefix into local headers and declared compressed bodies.
    let mut by_local: Vec<usize> = (0..records.len()).collect();
    by_local.sort_unstable_by_key(|&i| records[i].local);
    if records[by_local[0]].local != 0 {
        return Err(refusal("overlap_or_duplicate", records[by_local[0]].local));
    }
    let mut ends = vec![central; records.len()];
    for pair in by_local.windows(2) {
        let here = records[pair[0]].local;
        let next = records[pair[1]].local;
        if here >= next {
            return Err(refusal("overlap_or_duplicate", next));
        }
        ends[pair[0]] = next;
    }
    let mut entries = Vec::with_capacity(records.len());
    for (r, end) in records.into_iter().zip(ends) {
        entries.push(local(&mut io, r, end, policy)?);
    }
    Ok(Metadata {
        central_offset: central,
        central_bytes: size,
        eocd_offset: eocd,
        entries,
    })
}

fn footer<R: Read + Seek>(io: &mut Ranges<'_, R>, eocd: u64) -> HeaderResult<(u64, u64, u16)> {
    let mut bytes = [0; EOCD_BYTES as usize];
    io.bytes(eocd, io.length, &mut bytes)?;
    if bytes[..4] != *b"PK\x05\x06" || u16_at(&bytes, 20) != 0 {
        return Err(refusal("eocd_candidate", eocd));
    }
    let disk = u16_at(&bytes, 4);
    let start_disk = u16_at(&bytes, 6);
    let here = u16_at(&bytes, 8);
    let total = u16_at(&bytes, 10);
    let size = u32_at(&bytes, 12);
    let offset = u32_at(&bytes, 16);
    if [disk, start_disk, here, total].contains(&u16::MAX) || [size, offset].contains(&u32::MAX) {
        return Err(refusal("size_or_offset_sentinel", eocd));
    }
    if disk != 0 || start_disk != 0 || here != total {
        return Err(refusal("multi_disk", eocd + 4));
    }
    if !(1..=MAX_PARTS).contains(&total) {
        return Err(refusal("entry_limit", eocd + 10));
    }
    let offset = u64::from(offset);
    let size = u64::from(size);
    if offset.checked_add(size) != Some(eocd) {
        return Err(refusal("zip64_or_trailing_metadata", eocd));
    }
    if offset < LOCAL_BYTES || size < u64::from(total) * (CENTRAL_BYTES + 1) {
        return Err(refusal("candidate_header_range", offset));
    }
    Ok((offset, size, total))
}

fn directory<R: Read + Seek>(
    io: &mut Ranges<'_, R>,
    central: u64,
    eocd: u64,
    count: u16,
) -> HeaderResult<Vec<Record>> {
    let mut records: Vec<Record> = Vec::with_capacity(usize::from(count));
    let mut cursor = central;
    let mut total = 0_u64;
    for _ in 0..count {
        let mut bytes = [0; CENTRAL_BYTES as usize];
        io.bytes(cursor, eocd, &mut bytes)?;
        if bytes[..4] != *b"PK\x01\x02" {
            return Err(refusal("central_header", cursor));
        }
        let values = Fields::read(&bytes, 6);
        let local = u32_at(&bytes, 42);
        let disk = u16_at(&bytes, 34);
        if values.size_sentinel() || local == u32::MAX || disk == u16::MAX {
            return Err(refusal("size_or_offset_sentinel", cursor));
        }
        if disk != 0 {
            return Err(refusal("multi_disk", cursor + 34));
        }
        if values.flags & 8 != 0 {
            return Err(refusal("descriptor_forbidden", cursor + 8));
        }
        if values.flags != 0 || !matches!(values.method, 0 | 8) {
            return Err(refusal("unsupported_method_or_flags", cursor + 8));
        }
        if u16_at(&bytes, 30) != 0 {
            return Err(refusal("central_extra_forbidden", cursor + 30));
        }
        if u16_at(&bytes, 32) != 0 {
            return Err(refusal("central_comment_forbidden", cursor + 32));
        }
        let raw_count = u64::from(u16_at(&bytes, 28));
        if !(1..=NAME_LIMIT).contains(&raw_count) {
            return Err(refusal("unsafe_name", cursor + 28));
        }
        let local = u64::from(local);
        if local
            .checked_add(LOCAL_BYTES)
            .is_none_or(|end| end > central)
        {
            return Err(refusal("overlap_or_duplicate", cursor + 42));
        }
        let end_name = cursor + CENTRAL_BYTES;
        let mut raw_name = [0; NAME_LIMIT as usize];
        let name = &mut raw_name[..raw_count as usize];
        io.bytes(end_name, eocd, name)?;
        let name = safe_name(name, end_name)?;
        if records
            .iter()
            .any(|r| r.local == local || r.name.eq_ignore_ascii_case(&name))
        {
            return Err(refusal("overlap_or_duplicate", cursor));
        }
        let compressed = u64::from(values.compressed);
        let expanded = u64::from(values.expanded);
        if expanded > DECLARED_PART_LIMIT
            || compressed > FILE_LIMIT
            || expanded > RATIO_LIMIT * compressed
        {
            return Err(refusal("declared_size_limit", cursor + 20));
        }
        if (values.method == 0 && compressed != expanded) || (values.method == 8 && compressed == 0)
        {
            return Err(refusal("invalid_storage_sizes", cursor + 20));
        }
        total = total
            .checked_add(expanded)
            .filter(|&sum| sum <= DECLARED_TOTAL_LIMIT)
            .ok_or_else(|| refusal("declared_size_limit", cursor + 24))?;
        records.push(Record {
            name,
            local,
            central: cursor,
            values,
        });
        cursor = end_name + raw_count;
    }
    if cursor != eocd {
        return Err(refusal("zip64_or_trailing_metadata", cursor));
    }
    Ok(records)
}

fn local<R: Read + Seek>(
    io: &mut Ranges<'_, R>,
    record: Record,
    member_end: u64,
    policy: Policy,
) -> HeaderResult<Member> {
    // Central compressed size is the unique proposed size. Local values may
    // only agree with it, never change bounds or trigger another read route.
    let at = record.local;
    let start = member_end
        .checked_sub(u64::from(record.values.compressed))
        .ok_or_else(|| refusal("overlap_or_duplicate", at))?;
    if at.checked_add(LOCAL_BYTES).is_none_or(|end| end > start) {
        return Err(refusal("overlap_or_duplicate", at));
    }
    let mut bytes = [0; LOCAL_BYTES as usize];
    io.bytes(at, start, &mut bytes)?;
    if bytes[..4] != *b"PK\x03\x04" {
        return Err(refusal("local_header", at));
    }
    let values = Fields::read(&bytes, 4);
    if values.size_sentinel() {
        return Err(refusal("size_or_offset_sentinel", at));
    }
    let name_len = u64::from(u16_at(&bytes, 26));
    let extra_len = u64::from(u16_at(&bytes, 28));
    if !record.values.matches_other_record(values) || name_len != record.name.len() as u64 {
        return Err(refusal("local_central_mismatch", at));
    }
    let name_at = at + LOCAL_BYTES;
    let extra_at = name_at + name_len;
    if extra_at.checked_add(extra_len) != Some(start) {
        return Err(refusal("overlap_or_duplicate", at));
    }
    if extra_len > LOCAL_EXTRA_DIAGNOSTIC_LIMIT {
        return Err(refusal("extra_profile", extra_at));
    }
    let mut local_name = [0; NAME_LIMIT as usize];
    let name = &mut local_name[..name_len as usize];
    io.bytes(name_at, extra_at, name)?;
    if &*name != record.name.as_bytes() {
        return Err(refusal("local_central_mismatch", name_at));
    }
    let mut extra = [0; LOCAL_EXTRA_DIAGNOSTIC_LIMIT as usize];
    let extra = &mut extra[..extra_len as usize];
    io.bytes(extra_at, start, extra)?;
    let marker = local_marker(extra, extra_at, policy)?;
    if marker.is_some() {
        if values.version != 45
            || record.values.version != 20
            || values.method != 8
            || values.flags != 0
        {
            return Err(refusal("marker_versions", extra_at));
        }
    } else if values.version != record.values.version
        || (values.version != 20 && !(values.method == 0 && values.version == 10))
    {
        return Err(refusal("unsupported_version", at + 4));
    }
    Ok(Member {
        name: record.name,
        local_offset: at,
        central_offset: record.central,
        local_version: values.version,
        central_version: record.values.version,
        method: values.method,
        flags: values.flags,
        compressed_size: values.compressed,
        expanded_size: values.expanded,
        header_crc32: values.crc,
        member_start: start,
        member_end_exclusive: member_end,
        local_marker_offset: marker,
    })
}

fn local_marker(extra: &[u8], at: u64, policy: Policy) -> HeaderResult<Option<u64>> {
    let mut offset = 0;
    let mut found = None;
    let mut other = None;
    while offset < extra.len() {
        let start = at + offset as u64;
        let rest = &extra[offset..];
        if rest.len() < 4 {
            return Err(refusal("marker_framing", start));
        }
        let tag = u16_at(rest, 0);
        let size = usize::from(u16_at(rest, 2));
        let payload = rest
            .get(4..4 + size)
            .ok_or_else(|| refusal("marker_framing", start))?;
        if tag == 0x0001 {
            if !policy.permits_mlx_marker() {
                return Err(refusal("legacy_zip64_marker_refused", start));
            }
            if size != 16 {
                return Err(refusal("marker_framing", start));
            }
            if payload.iter().any(|&b| b != 0) {
                return Err(refusal("zero_marker_payload", start + 4));
            }
            if found.is_some() {
                return Err(refusal("duplicate_marker", start));
            }
            found = Some(start);
        } else {
            other = Some(start);
        }
        offset += 4 + size;
    }
    if let Some(start) = other {
        return Err(refusal("extra_profile", start));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_and_explicit_marker_policies_never_fall_through() {
        let mut marker = [0; 20];
        marker[0] = 1;
        marker[2] = 16;
        assert_eq!(local_marker(&marker, 9, Policy::ExplicitMlx), Ok(Some(9)));
        assert_eq!(
            local_marker(&marker, 9, Policy::StrictControl),
            Err(refusal("legacy_zip64_marker_refused", 9)),
        );
        assert_eq!(local_marker(&[], 9, Policy::StrictControl), Ok(None));
    }
}
