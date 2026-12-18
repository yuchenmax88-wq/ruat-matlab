//! Inspect a bounded, unstable monolithic project-definition profile.
//! Byte-slice only. No XML expansion, process, filesystem, or renderer.

pub const MAX_BYTES: usize = 8192;
pub const MAX_DEPTH: usize = 12;
pub const MAX_ELEMENTS: usize = 256;
pub const MAX_ATTRIBUTES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalKind {
    InputLimit,
    DepthLimit,
    ElementLimit,
    AttributeLimit,
    Encoding,
    Declaration,
    ForbiddenMarkup,
    Namespace,
    Syntax,
    UnexpectedText,
    NotMonolithicDefinition,
    UnknownElement,
    UnknownAttribute,
    DuplicateAttribute,
    DuplicateRole,
    DuplicateIdentity,
    MissingRole,
    UnknownRoleValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub kind: RefusalKind,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberKind {
    NonDirectoryRecord,
    MarkedDirectory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    pub span: Span,
    pub kind: MemberKind,
    pub nested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Basic,
    StartUp,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub span: Span,
    pub kind: EntryKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceRole {
    ProjectPath,
    ProjectReference,
    WorkingFolder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LexicalReference {
    RelativeWithoutEscape,
    RelativeEscapesRoot,
    RootedOrExternal,
    Unclassified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference {
    pub span: Span,
    pub value_span: Span,
    pub role: ReferenceRole,
    pub lexical: LexicalReference,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectName<'a> {
    pub value: &'a str,
    pub span: Span,
}

/// Spans use zero-based, half-open byte coordinates in the original input.
/// Record lists are actual declarations, in source order, not existence checks.
#[derive(Debug, PartialEq, Eq)]
pub struct Definition<'a> {
    pub name: ProjectName<'a>,
    pub elements: usize,
    pub max_depth: usize,
    pub members: Vec<Member>,
    pub entries: Vec<Entry>,
    pub references: Vec<Reference>,
}

use RefusalKind::*;

type Result<T> = std::result::Result<T, Refusal>;

fn fail<T>(kind: RefusalKind, offset: usize) -> Result<T> {
    Err(Refusal { kind, offset })
}

#[derive(Clone, Copy)]
enum Action {
    Opaque,
    Root,
    Collection,
    ProjectData,
    Name,
    MemberRecord(bool),
    Directory,
    EntryRecord,
    EntryInfo,
    Ref(ReferenceRole),
    RefInfo,
}

use Action::*;

struct Rule {
    path: &'static str,
    attrs: &'static [&'static str],
    repeated: bool,
    action: Action,
}

macro_rules! r {
    ($path:literal, $repeat:literal, $action:expr, $($attr:literal),* $(,)?) => {
        Rule { path: $path, attrs: &[$($attr),*], repeated: $repeat, action: $action }
    };
}

// Closed vocabulary only. An observed attribute union is not a required schema.
const RULES: &[Rule] = &[
    r!("project", false, Root, "MetadataType"),
    r!("project/Categories", false, Collection, "Location"),
    r!("project/Categories/Category", true, Opaque, "Location"),
    r!(
        "project/Categories/Category/Info",
        false,
        Opaque,
        "DataType",
        "Name",
        "ReadOnly",
        "SingleValued"
    ),
    r!(
        "project/Categories/Category/Label",
        true,
        Opaque,
        "Location"
    ),
    r!(
        "project/Categories/Category/Label/Info",
        false,
        Opaque,
        "Name",
        "ReadOnly"
    ),
    r!("project/EntryPoints", false, Collection, "Location"),
    r!(
        "project/EntryPoints/EntryPoint",
        true,
        EntryRecord,
        "Location"
    ),
    r!(
        "project/EntryPoints/EntryPoint/Info",
        false,
        EntryInfo,
        "File",
        "Icon",
        "Name",
        "Type",
        "Visible"
    ),
    r!(
        "project/EntryPoints/EntryPoint/Info/Extension",
        true,
        Opaque,
        "Name",
        "Value"
    ),
    r!("project/Files", false, Collection, "Location"),
    r!("project/Files/File", true, MemberRecord(false), "Location"),
    r!(
        "project/Files/File/DIR_SIGNIFIER",
        false,
        Directory,
        "Location"
    ),
    r!("project/Files/File/DIR_SIGNIFIER/Info", false, Opaque,),
    r!(
        "project/Files/File/File",
        true,
        MemberRecord(true),
        "Location"
    ),
    r!("project/Files/File/File/Info", false, Opaque,),
    r!(
        "project/Files/File/File/Info/Category",
        true,
        Opaque,
        "UUID"
    ),
    r!(
        "project/Files/File/File/Info/Category/Label",
        true,
        Opaque,
        "UUID"
    ),
    r!(
        "project/Files/File/File/LabelData",
        false,
        Opaque,
        "Location"
    ),
    r!("project/Files/File/File/LabelData/Info", false, Opaque,),
    r!(
        "project/Files/File/File/LabelData/Info/Label",
        true,
        Opaque,
        "UUID",
        "Value"
    ),
    r!("project/Files/File/Info", false, Opaque,),
    r!("project/Files/File/Info/Category", true, Opaque, "UUID"),
    r!(
        "project/Files/File/Info/Category/Label",
        true,
        Opaque,
        "UUID"
    ),
    r!("project/Info", false, ProjectData, "Location"),
    r!("project/Info/Info", false, Name, "Name"),
    r!("project/ProjectPath", false, Collection, "Location"),
    r!(
        "project/ProjectPath/Reference",
        true,
        Ref(ReferenceRole::ProjectPath),
        "Location"
    ),
    r!(
        "project/ProjectPath/Reference/Info",
        false,
        RefInfo,
        "Ref",
        "Type"
    ),
    r!("project/References", false, Collection, "Location"),
    r!(
        "project/References/Reference",
        true,
        Ref(ReferenceRole::ProjectReference),
        "Location"
    ),
    r!(
        "project/References/Reference/Info",
        false,
        RefInfo,
        "Ref",
        "Type"
    ),
    r!("project/WorkingFolders", false, Collection, "Location"),
    r!(
        "project/WorkingFolders/Reference",
        true,
        Ref(ReferenceRole::WorkingFolder),
        "Location"
    ),
    r!(
        "project/WorkingFolders/Reference/Info",
        false,
        RefInfo,
        "Ref",
        "Type"
    ),
];

struct Attr<'a> {
    name: &'a str,
    offset: usize,
    value: &'a str,
    span: Span,
}

struct Tag<'a> {
    name: &'a str,
    offset: usize,
    start: usize,
    attrs: Vec<Attr<'a>>,
    empty: bool,
}

impl<'a> Tag<'a> {
    fn attr(&self, name: &str) -> Option<&Attr<'a>> {
        self.attrs.iter().find(|a| a.name == name)
    }

    fn required(&self, name: &str) -> Result<&Attr<'a>> {
        self.attr(name).ok_or(Refusal {
            kind: MissingRole,
            offset: self.offset,
        })
    }

    fn exact(&self, name: &str, value: &str, kind: RefusalKind) -> Result<()> {
        let a = self.required(name)?;
        if a.value != value {
            return fail(kind, a.span.start);
        }
        Ok(())
    }
}

struct Scan<'a> {
    s: &'a str,
    i: usize,
}

fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn first_name(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

impl<'a> Scan<'a> {
    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }

    fn next_is(&self, word: &str) -> bool {
        self.s.as_bytes()[self.i..].starts_with(word.as_bytes())
    }

    fn eat(&mut self, word: &str) -> bool {
        if !self.next_is(word) {
            return false;
        }
        self.i += word.len();
        true
    }

    fn whitespace(&mut self) -> bool {
        let i = self.i;
        while self.peek().is_some_and(space) {
            self.i += 1;
        }
        self.i != i
    }

    fn word(&mut self) -> Result<(&'a str, usize)> {
        let i = self.i;
        if self.peek() == Some(b':') {
            return fail(Namespace, self.i);
        }
        if !self.peek().is_some_and(first_name) {
            return fail(Syntax, self.i);
        }
        self.i += 1;
        while self
            .peek()
            .is_some_and(|b| first_name(b) || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
        {
            self.i += 1;
        }
        if self.peek() == Some(b':') {
            return fail(Namespace, self.i);
        }
        Ok((&self.s[i..self.i], i))
    }

    fn attr(&mut self) -> Result<Attr<'a>> {
        let (name, offset) = self.word()?;
        if name == "xmlns" {
            return fail(Namespace, offset);
        }
        self.whitespace();
        if !self.eat("=") {
            return fail(Syntax, self.i);
        }
        self.whitespace();
        let Some(quote @ (b'\'' | b'"')) = self.peek() else {
            return fail(Syntax, self.i);
        };
        self.i += 1;
        let start = self.i;
        while let Some(b) = self.peek() {
            if b == quote {
                let end = self.i;
                self.i += 1;
                return Ok(Attr {
                    name,
                    offset,
                    value: &self.s[start..end],
                    span: Span { start, end },
                });
            }
            match b {
                b'&' => return fail(ForbiddenMarkup, self.i),
                b'<' => return fail(Syntax, self.i),
                _ => self.i += 1,
            }
        }
        fail(Syntax, self.i)
    }

    fn declaration(&mut self) -> Result<()> {
        self.eat("\u{feff}");
        let start = self.i;
        if self.next_is("<!") {
            return fail(ForbiddenMarkup, start);
        }
        if !self.eat("<?xml") || !self.whitespace() {
            return fail(Declaration, start);
        }
        let version = self.attr()?;
        if version.name != "version" || version.value != "1.0" || !self.whitespace() {
            return fail(Declaration, version.offset);
        }
        let encoding = self.attr()?;
        if encoding.name != "encoding" || !encoding.value.eq_ignore_ascii_case("UTF-8") {
            return fail(Declaration, encoding.offset);
        }
        self.whitespace();
        if !self.eat("?>") {
            return fail(Declaration, self.i);
        }
        Ok(())
    }

    fn start(&mut self) -> Result<Tag<'a>> {
        let start = self.i;
        if !self.eat("<") {
            return fail(Syntax, start);
        }
        if matches!(self.peek(), Some(b'!' | b'?')) {
            return fail(ForbiddenMarkup, start);
        }
        let (name, offset) = self.word()?;
        let mut attrs: Vec<Attr<'a>> = Vec::new();
        loop {
            let gap = self.whitespace();
            let empty = self.eat("/>");
            if empty || self.eat(">") {
                return Ok(Tag {
                    name,
                    offset,
                    start,
                    attrs,
                    empty,
                });
            }
            if !gap {
                return fail(Syntax, self.i);
            }
            if attrs.len() >= MAX_ATTRIBUTES {
                return fail(AttributeLimit, self.i);
            }
            let x = self.attr()?;
            if attrs.iter().any(|a| a.name == x.name) {
                return fail(DuplicateAttribute, x.offset);
            }
            attrs.push(x);
        }
    }

    fn end(&mut self, expected: &str) -> Result<()> {
        if !self.eat("</") {
            return fail(Syntax, self.i);
        }
        let (name, offset) = self.word()?;
        if name != expected {
            return fail(Syntax, offset);
        }
        self.whitespace();
        if !self.eat(">") {
            return fail(Syntax, self.i);
        }
        Ok(())
    }
}

fn classify(s: &str) -> LexicalReference {
    let b = s.as_bytes();
    if b.is_empty()
        || b.iter().any(|b| b.is_ascii_control() || *b == b'%')
        || b.first().is_some_and(|b| space(*b))
        || b.last().is_some_and(|b| space(*b))
    {
        return LexicalReference::Unclassified;
    }
    if matches!(b.first().copied(), Some(b'/' | b'\\')) {
        return LexicalReference::RootedOrExternal;
    }
    if let Some((prefix, _)) = s.split_once(':') {
        if prefix.starts_with(|c: char| c.is_ascii_alphabetic())
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
        {
            return LexicalReference::RootedOrExternal;
        }
        return LexicalReference::Unclassified;
    }
    let mut depth = 0;
    for part in s.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." if depth == 0 => return LexicalReference::RelativeEscapesRoot,
            ".." => depth -= 1,
            _ => depth += 1,
        }
    }
    LexicalReference::RelativeWithoutEscape
}

struct Frame<'a> {
    rule: &'static Rule,
    qname: &'a str,
    start: usize,
    seen: u64,
    locations: Vec<(usize, &'a str)>,
    has_nested_member: bool,
    has_directory: bool,
    entry: Option<EntryKind>,
    reference: Option<(Span, LexicalReference)>,
}

#[derive(Default)]
struct Draft<'a> {
    name: Option<ProjectName<'a>>,
    members: Vec<Member>,
    entries: Vec<Entry>,
    references: Vec<Reference>,
}

fn enter<'a>(
    tag: &Tag<'a>,
    parent: Option<&mut Frame<'a>>,
    draft: &mut Draft<'a>,
) -> Result<Frame<'a>> {
    let rule = if let Some(p) = parent {
        let Some((id, r)) = RULES
            .iter()
            .enumerate()
            .find(|(_, r)| r.path.rsplit_once('/') == Some((p.rule.path, tag.name)))
        else {
            return fail(UnknownElement, tag.offset);
        };
        let mask = 1_u64 << id;
        if !r.repeated && p.seen & mask != 0 {
            return fail(DuplicateRole, tag.offset);
        }
        if matches!(r.action, MemberRecord(_) | EntryRecord | Ref(_))
            && let Some(a) = tag.attr("Location")
        {
            if a.value.is_empty() {
                return fail(UnknownRoleValue, a.span.start);
            }
            if p.locations.contains(&(id, a.value)) {
                return fail(DuplicateIdentity, a.span.start);
            }
            p.locations.push((id, a.value));
        }
        p.seen |= mask;
        p.has_nested_member |= matches!(r.action, MemberRecord(true));
        p.has_directory |= matches!(r.action, Directory);
        r
    } else {
        if tag.name != "project" {
            return fail(NotMonolithicDefinition, tag.offset);
        }
        &RULES[0]
    };
    if let Some(a) = tag.attrs.iter().find(|a| !rule.attrs.contains(&a.name)) {
        return fail(UnknownAttribute, a.offset);
    }
    let mut frame = Frame {
        rule,
        qname: tag.name,
        start: tag.start,
        seen: 0,
        locations: Vec::new(),
        has_nested_member: false,
        has_directory: false,
        entry: None,
        reference: None,
    };
    match rule.action {
        Root => tag.exact("MetadataType", "monolithic", NotMonolithicDefinition)?,
        Collection => tag.exact("Location", "Root", UnknownRoleValue)?,
        ProjectData => tag.exact("Location", "ProjectData", UnknownRoleValue)?,
        Name => {
            let a = tag.required("Name")?;
            if a.value.trim().is_empty() || a.value.chars().any(char::is_control) {
                return fail(UnknownRoleValue, a.span.start);
            }
            draft.name = Some(ProjectName {
                value: a.value,
                span: a.span,
            });
        }
        EntryInfo => {
            let a = tag.required("Type")?;
            frame.entry = Some(match a.value {
                "Basic" => EntryKind::Basic,
                "StartUp" => EntryKind::StartUp,
                "Shutdown" => EntryKind::Shutdown,
                _ => return fail(UnknownRoleValue, a.span.start),
            });
        }
        RefInfo => {
            let a = tag.required("Ref")?;
            if a.value.is_empty() {
                return fail(UnknownRoleValue, a.span.start);
            }
            frame.reference = Some((a.span, classify(a.value)));
        }
        _ => {}
    }
    Ok(frame)
}

fn leave(
    frame: Frame<'_>,
    end: usize,
    parent: Option<&mut Frame<'_>>,
    draft: &mut Draft<'_>,
) -> Result<()> {
    let span = Span {
        start: frame.start,
        end,
    };
    match frame.rule.action {
        MemberRecord(nested) => {
            if frame.has_nested_member && !frame.has_directory {
                return fail(MissingRole, span.start);
            }
            let kind = if frame.has_directory {
                MemberKind::MarkedDirectory
            } else {
                MemberKind::NonDirectoryRecord
            };
            draft.members.push(Member { span, kind, nested });
        }
        EntryInfo => {
            let Some(p) = parent else {
                return fail(Syntax, span.start);
            };
            p.entry = frame.entry;
        }
        EntryRecord => {
            let Some(kind) = frame.entry else {
                return fail(MissingRole, span.start);
            };
            draft.entries.push(Entry { span, kind });
        }
        RefInfo => {
            let Some(p) = parent else {
                return fail(Syntax, span.start);
            };
            p.reference = frame.reference;
        }
        Ref(role) => {
            let Some((value_span, lexical)) = frame.reference else {
                return fail(MissingRole, span.start);
            };
            draft.references.push(Reference {
                span,
                value_span,
                role,
                lexical,
            });
        }
        _ => {}
    }
    Ok(())
}

fn xml_char(c: char) -> bool {
    matches!(c as u32, 0x9 | 0xa | 0xd | 0x20..=0xd7ff | 0xe000..=0xfffd | 0x10000..=0x10ffff)
}

/// Does not attach, execute, link, decode a launcher, open a path, or write output.
pub fn inspect_definition(input: &[u8]) -> Result<Definition<'_>> {
    if input.len() > MAX_BYTES {
        return fail(InputLimit, MAX_BYTES);
    }
    let s = std::str::from_utf8(input).map_err(|e| Refusal {
        kind: Encoding,
        offset: e.valid_up_to(),
    })?;
    if let Some((i, _)) = s.char_indices().find(|(_, c)| !xml_char(*c)) {
        return fail(Encoding, i);
    }
    let mut x = Scan { s, i: 0 };
    x.declaration()?;
    let mut frames: Vec<Frame<'_>> = Vec::new();
    let mut draft = Draft::default();
    let mut elements = 0;
    let mut max_depth = 0;
    loop {
        x.whitespace();
        if x.next_is("</") {
            let Some(f) = frames.pop() else {
                return fail(Syntax, x.i);
            };
            x.end(f.qname)?;
            leave(f, x.i, frames.last_mut(), &mut draft)?;
            if frames.is_empty() {
                break;
            }
            continue;
        }
        match x.peek() {
            Some(b'<') => {}
            Some(b'&') => return fail(ForbiddenMarkup, x.i),
            Some(_) => return fail(UnexpectedText, x.i),
            None => return fail(Syntax, x.i),
        }
        if frames.len() == MAX_DEPTH {
            return fail(DepthLimit, x.i);
        }
        if elements == MAX_ELEMENTS {
            return fail(ElementLimit, x.i);
        }
        let tag = x.start()?;
        elements += 1;
        max_depth = max_depth.max(frames.len() + 1);
        let f = enter(&tag, frames.last_mut(), &mut draft)?;
        if tag.empty {
            leave(f, x.i, frames.last_mut(), &mut draft)?;
            if frames.is_empty() {
                break;
            }
        } else {
            frames.push(f);
        }
    }
    x.whitespace();
    if let Some(b) = x.peek() {
        if b == b'&' || x.next_is("<?") || x.next_is("<!") {
            return fail(ForbiddenMarkup, x.i);
        }
        return fail(Syntax, x.i);
    }
    let Some(name) = draft.name else {
        return fail(MissingRole, x.i);
    };
    draft.members.sort_unstable_by_key(|m| m.span.start);
    Ok(Definition {
        name,
        elements,
        max_depth,
        members: draft.members,
        entries: draft.entries,
        references: draft.references,
    })
}
