//! Bounded carrier only. A successful byte read is not an SLX semantic proof.
use ruat::exchange::mlx_headers::{Member as Header, inspect_mlx};
use ruat_slx_members::{Fault, Member, decode_members};
use std::{
    fmt,
    io::{Read, Seek, SeekFrom},
};

#[repr(usize)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Part {
    Types,
    RootRels,
    DiagramRels,
    ConfigRels,
    Diagram,
    ConfigInfo,
    Config,
    System,
    Defaults,
    Dictionary,
    Schedule,
    Interface,
    Release,
    CoreProps,
    MwCore,
    MwCoreExt,
    ScheduleEditor,
    Window,
}
impl Part {
    pub(super) const ALL: [Self; 18] = [
        Self::Types,
        Self::RootRels,
        Self::DiagramRels,
        Self::ConfigRels,
        Self::Diagram,
        Self::ConfigInfo,
        Self::Config,
        Self::System,
        Self::Defaults,
        Self::Dictionary,
        Self::Schedule,
        Self::Interface,
        Self::Release,
        Self::CoreProps,
        Self::MwCore,
        Self::MwCoreExt,
        Self::ScheduleEditor,
        Self::Window,
    ];
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Types => "[Content_Types].xml",
            Self::RootRels => "_rels/.rels",
            Self::DiagramRels => "simulink/_rels/blockdiagram.xml.rels",
            Self::ConfigRels => "simulink/_rels/configSetInfo.xml.rels",
            Self::Diagram => "simulink/blockdiagram.xml",
            Self::ConfigInfo => "simulink/configSetInfo.xml",
            Self::Config => "simulink/configSet0.xml",
            Self::System => "simulink/systems/system_root.xml",
            Self::Defaults => "simulink/bddefaults.xml",
            Self::Dictionary => "simulink/modelDictionary.xml",
            Self::Schedule => "simulink/ScheduleCore.xml",
            Self::Interface => "simulink/graphicalInterface.json",
            Self::Release => "metadata/mwcorePropertiesReleaseInfo.xml",
            Self::CoreProps => "metadata/coreProperties.xml",
            Self::MwCore => "metadata/mwcoreProperties.xml",
            Self::MwCoreExt => "metadata/mwcorePropertiesExtension.xml",
            Self::ScheduleEditor => "simulink/ScheduleEditor.xml",
            Self::Window => "simulink/windowsInfo.xml",
        }
    }
    fn method(self) -> u16 {
        match self {
            Self::Types
            | Self::RootRels
            | Self::DiagramRels
            | Self::ConfigRels
            | Self::Release
            | Self::CoreProps
            | Self::MwCore
            | Self::MwCoreExt => 8,
            _ => 0,
        }
    }
    fn opaque(self) -> bool {
        matches!(
            self,
            Self::CoreProps | Self::MwCore | Self::MwCoreExt | Self::ScheduleEditor | Self::Window
        )
    }
    fn cap(self) -> u64 {
        if self == Self::Config { 65_536 } else { 16_384 }
    }
}
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Refusal {
    class: &'static str,
    part: Option<Part>,
    at: u64,
    reason: &'static str,
}
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "P_SLX_{} {} {} at byte {}",
            self.class,
            self.part.map_or("package", Part::key),
            self.reason,
            self.at
        )
    }
}
fn bad(class: &'static str, part: Option<Part>, at: u64, reason: &'static str) -> Refusal {
    Refusal {
        class,
        part,
        at,
        reason,
    }
}
type Result<T> = std::result::Result<T, Refusal>;
const MAX_SELECTED: u64 = 65_536;
fn at(
    r: &mut (impl Read + Seek),
    part: Option<Part>,
    from: u64,
    upper: u64,
    dst: &mut [u8],
) -> Result<()> {
    if from
        .checked_add(dst.len() as u64)
        .is_none_or(|end| end > upper)
    {
        return Err(bad("CARRIER", part, from, "verified-range"));
    }
    if r.seek(SeekFrom::Start(from)).ok() != Some(from) || r.read_exact(dst).is_err() {
        return Err(bad("CARRIER", part, from, "input-read"));
    }
    Ok(())
}
pub(super) struct Catalog<'a, R> {
    reader: &'a mut R,
    entries: [Option<Header>; 18],
    used: [bool; 18],
    decoded: u64,
}
pub(super) fn bind<R: Read + Seek>(reader: &mut R, len: u64) -> Result<Catalog<'_, R>> {
    let m = inspect_mlx(reader, len).map_err(|e| bad("CARRIER", None, e.offset, e.reason))?;
    if m.entries.len() != Part::ALL.len() {
        return Err(bad("CARRIER", None, m.central_offset, "role-count"));
    }
    let mut entries = [const { None }; 18];
    for h in m.entries {
        let Some(role) = Part::ALL.iter().copied().find(|p| p.key() == h.name) else {
            return Err(bad("CARRIER", None, h.central_offset, "unknown-part"));
        };
        if entries[role as usize].is_some()
            || h.central_version != 20
            || h.local_version != 20
            || h.flags != 0
            || h.method != role.method()
            || h.local_marker_offset.is_some()
        {
            return Err(bad(
                "CARRIER",
                Some(role),
                h.central_offset,
                "r2024b-header-profile",
            ));
        }
        let mut c = [0; 46];
        at(reader, Some(role), h.central_offset, m.eocd_offset, &mut c)?;
        let attrs = u16::from_le_bytes([c[36], c[37]]);
        let expected = if h.method == 8 { 1 } else { 0 };
        if &c[..4] != b"PK\x01\x02" || c[4..6] != [0, 0] || attrs != expected || c[38..42] != [0; 4]
        {
            return Err(bad(
                "CARRIER",
                Some(role),
                h.central_offset,
                "r2024b-creator-attributes",
            ));
        }
        if h.member_start.checked_add(u64::from(h.compressed_size)) != Some(h.member_end_exclusive)
            || h.member_end_exclusive > m.central_offset
        {
            return Err(bad(
                "CARRIER",
                Some(role),
                h.central_offset,
                "selected-geometry",
            ));
        }
        entries[role as usize] = Some(h);
    }
    if entries.iter().any(Option::is_none) {
        return Err(bad("CARRIER", None, m.central_offset, "missing-part"));
    }
    Ok(Catalog {
        reader,
        entries,
        used: [false; 18],
        decoded: 0,
    })
}

impl<R: Read + Seek> Catalog<'_, R> {
    // Stage checks below are I/O ordering only. The enclosing pipeline must
    // verify the preceding semantic proof before selecting the next stage.
    pub(super) fn read_package(&mut self) -> Result<[Vec<u8>; 2]> {
        if self.used.iter().any(|v| *v) {
            return Err(bad("CARRIER", None, 0, "stage-order"));
        }
        self.read([Part::Types, Part::RootRels])
    }
    pub(super) fn read_links(&mut self) -> Result<[Vec<u8>; 5]> {
        if !self.used[Part::Types as usize] || !self.used[Part::RootRels as usize] {
            return Err(bad("CARRIER", None, 0, "stage-order"));
        }
        self.read([
            Part::DiagramRels,
            Part::ConfigRels,
            Part::Diagram,
            Part::ConfigInfo,
            Part::Release,
        ])
    }
    pub(super) fn read_model(&mut self) -> Result<[Vec<u8>; 6]> {
        if ![
            Part::DiagramRels,
            Part::ConfigRels,
            Part::Diagram,
            Part::ConfigInfo,
            Part::Release,
        ]
        .into_iter()
        .all(|p| self.used[p as usize])
        {
            return Err(bad("CARRIER", None, 0, "stage-order"));
        }
        self.read([
            Part::System,
            Part::Config,
            Part::Defaults,
            Part::Dictionary,
            Part::Schedule,
            Part::Interface,
        ])
    }
    fn read<const N: usize>(&mut self, roles: [Part; N]) -> Result<[Vec<u8>; N]> {
        let mut used = self.used;
        let mut total = self.decoded;
        let mut planned = Vec::with_capacity(N);
        for p in roles {
            let h = self.entries[p as usize]
                .as_ref()
                .ok_or_else(|| bad("CARRIER", Some(p), 0, "missing-part"))?;
            if p.opaque() || used[p as usize] {
                return Err(bad(
                    "CARRIER",
                    Some(p),
                    h.central_offset,
                    "not-selected-or-duplicate",
                ));
            }
            let packed = u64::from(h.compressed_size);
            let expanded = u64::from(h.expanded_size);
            if packed == 0 || packed > p.cap() || expanded == 0 || expanded > p.cap() {
                return Err(bad(
                    "STORAGE",
                    Some(p),
                    h.central_offset,
                    "selected-part-cap",
                ));
            }
            total = total
                .checked_add(expanded)
                .filter(|n| *n <= MAX_SELECTED)
                .ok_or_else(|| {
                    bad(
                        "STORAGE",
                        Some(p),
                        h.central_offset,
                        "aggregate-selected-cap",
                    )
                })?;
            planned.push((
                p,
                h.member_start,
                h.member_end_exclusive,
                packed as usize,
                expanded as usize,
                h.method,
                h.header_crc32,
            ));
            used[p as usize] = true;
        }
        let mut bytes = Vec::new();
        let mut members = Vec::with_capacity(N);
        for &(p, start, end, packed, expanded, method, crc32) in &planned {
            let lo = bytes.len();
            let hi = lo
                .checked_add(packed)
                .filter(|n| *n <= MAX_SELECTED as usize)
                .ok_or_else(|| bad("STORAGE", Some(p), start, "packed-stage-cap"))?;
            bytes.resize(hi, 0);
            at(self.reader, Some(p), start, end, &mut bytes[lo..hi])?;
            members.push(Member {
                body: lo..hi,
                packed,
                expanded,
                method,
                crc32,
            });
        }
        let decoded = decode_members(&bytes, &members).map_err(|e| {
            let (part, offset) = e
                .member
                .and_then(|i| planned.get(i))
                .map_or((None, 0), |x| (Some(x.0), x.1));
            let why = match e.fault {
                Fault::Limit | Fault::Allocation => "decoder-cap",
                Fault::Method => "compression-method",
                Fault::Span => "compressed-span",
                Fault::Length => "expanded-length",
                Fault::InvalidStream => "deflate-stream",
                Fault::Trailing => "deflate-trailing",
                Fault::BlockLimit => "deflate-block-cap",
                Fault::Checksum => "body-crc",
            };
            bad("STORAGE", part, offset, why)
        })?;
        let output = decoded
            .try_into()
            .map_err(|_| bad("STORAGE", None, 0, "decoder-contract"))?;
        self.used = used;
        self.decoded = total;
        Ok(output)
    }
}
