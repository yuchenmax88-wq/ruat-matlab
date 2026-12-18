//! Classic text MDL inspection and one bounded, inert native projection.
//! No script, callback, mask, workspace, library, or reference is evaluated.
use crate::{
    Result,
    engineering_project::{CanvasCheck, EngineeringProject},
    graph_document::GraphDocument,
    report::quote,
};
use std::{collections::BTreeSet, fmt::Write as _};

pub const FILE_LIMIT: usize = 256 * 1024;
const TOKEN_LIMIT: usize = 32_768;
const TOKEN_BYTES: usize = 4096;
const DEPTH_LIMIT: usize = 32;
const BLOCK_LIMIT: usize = 128;
const EDGE_LIMIT: usize = 512;
const REPORT_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Span {
    start: usize,
    end: usize,
}

struct Source<'a> {
    text: &'a str,
    bom: bool,
    lines: Vec<usize>,
}

impl<'a> Source<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self> {
        if bytes.len() > FILE_LIMIT {
            return Err("P_MDL_LIMIT input exceeds 262144 bytes".into());
        }
        if bytes.starts_with(b"PK\x03\x04")
            || bytes.starts_with(b"PK\x05\x06")
            || bytes.starts_with(b"PK\x07\x08")
        {
            return Err("P_MDL_FORMAT expected classic Model brace text".into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "P_MDL_ENCODING expected UTF-8")?;
        let bom = text.starts_with('\u{feff}');
        let from = if bom { 3 } else { 0 };
        let mut lines = vec![from];
        for (i, b) in bytes.iter().copied().enumerate().skip(from) {
            match b {
                b'\n' => lines.push(i + 1),
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => (),
                b'\t' | 0x20..=0x7e | 0x80..=0xff => (),
                _ => return Err("P_MDL_ENCODING NUL, bare CR or raw control is not allowed".into()),
            }
        }
        Ok(Self { text, bom, lines })
    }

    fn start(&self) -> usize {
        self.lines[0]
    }

    fn raw(&self, s: Span) -> &str {
        &self.text[s.start..s.end]
    }

    fn location(&self, s: Span) -> (usize, usize) {
        let i = self.lines.partition_point(|&offset| offset <= s.start) - 1;
        (i + 1, s.start - self.lines[i] + 1)
    }

    fn at(&self, code: &str, s: Span, reason: &str) -> String {
        let (l, c) = self.location(s);
        format!("{code} line {l} column {c}: {reason}")
    }

    fn span_json(&self, s: Span) -> String {
        let (line, column) = self.location(s);
        format!(
            r#"{{"start":{},"end":{},"line":{line},"column":{column}}}"#,
            s.start, s.end
        )
    }
}

#[derive(Clone)]
enum TokenKind<'a> {
    Word(&'a str),
    String(String),
    Open,
    Close,
    List,
    EndList,
}

#[derive(Clone)]
struct Token<'a> {
    kind: TokenKind<'a>,
    span: Span,
}

fn tokenize<'a>(source: &Source<'a>) -> Result<Vec<Token<'a>>> {
    let bytes = source.text.as_bytes();
    let mut i = source.start();
    let mut tokens = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\n' | b'\r' | b'\t' => {
                i += 1;
                continue;
            }
            b'#' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            _ => (),
        }
        if tokens.len() == TOKEN_LIMIT {
            return Err("P_MDL_LIMIT token limit exceeded".into());
        }
        let start = i;
        let punctuation = match bytes[i] {
            b'{' => Some(TokenKind::Open),
            b'}' => Some(TokenKind::Close),
            b'[' => Some(TokenKind::List),
            b']' => Some(TokenKind::EndList),
            _ => None,
        };
        let kind = if let Some(kind) = punctuation {
            i += 1;
            kind
        } else if bytes[i] == b'"' {
            i += 1;
            let mut part = i;
            let mut decoded = String::new();
            loop {
                let marker = Span { start, end: i };
                if i - start > TOKEN_BYTES {
                    return Err(source.at(
                        "P_MDL_LIMIT",
                        marker,
                        "quoted fragment exceeds 4096 bytes",
                    ));
                }
                match bytes.get(i).copied() {
                    None | Some(b'\n' | b'\r') => {
                        return Err(source.at(
                            "P_MDL_SYNTAX",
                            marker,
                            "unterminated quoted fragment",
                        ));
                    }
                    Some(b'"') => {
                        decoded.push_str(&source.text[part..i]);
                        i += 1;
                        break;
                    }
                    Some(b'\\') => {
                        decoded.push_str(&source.text[part..i]);
                        let escape = Span {
                            start: i,
                            end: i + 1,
                        };
                        i += 1;
                        let c = match bytes.get(i).copied() {
                            Some(b'"') => '"',
                            Some(b'\\') => '\\',
                            Some(b'n') => '\n',
                            Some(b'r') => '\r',
                            Some(b't') => '\t',
                            _ => {
                                return Err(source.at(
                                    "P_MDL_SYNTAX",
                                    escape,
                                    "unknown quoted escape",
                                ));
                            }
                        };
                        decoded.push(c);
                        i += 1;
                        part = i;
                    }
                    Some(_) => i += 1,
                }
            }
            TokenKind::String(decoded)
        } else {
            while i < bytes.len()
                && !matches!(
                    bytes[i],
                    b' ' | b'\r' | b'\n' | b'\t' | b'"' | b'#' | b'{' | b'}' | b'[' | b']'
                )
            {
                i += 1;
            }
            TokenKind::Word(&source.text[start..i])
        };
        let span = Span { start, end: i };
        if i - start > TOKEN_BYTES {
            return Err(source.at("P_MDL_LIMIT", span, "token exceeds 4096 bytes"));
        }
        tokens.push(Token { kind, span });
    }
    Ok(tokens)
}

enum Value<'a> {
    Word(&'a str),
    Text(String, usize),
    Vector,
    Group(Vec<Field<'a>>),
}

struct Field<'a> {
    key: &'a str,
    key_span: Span,
    span: Span,
    value_span: Span,
    value: Value<'a>,
}

impl<'a> Field<'a> {
    fn children(&self) -> Option<&[Field<'a>]> {
        match &self.value {
            Value::Group(children) => Some(children),
            _ => None,
        }
    }
    fn decoded(&self) -> Option<&str> {
        match &self.value {
            Value::Word(s) => Some(s),
            Value::Text(s, _) => Some(s),
            _ => None,
        }
    }
    fn one_quote(&self) -> Option<&str> {
        match &self.value {
            Value::Text(s, 1) => Some(s),
            _ => None,
        }
    }
    fn vector<'s>(&self, src: &'s Source<'_>) -> Option<&'s str> {
        matches!(self.value, Value::Vector).then(|| src.raw(self.value_span))
    }
}

struct Parser<'a, 's> {
    source: &'s Source<'a>,
    tokens: Vec<Token<'a>>,
    position: usize,
}

impl<'a> Parser<'a, '_> {
    fn next(&mut self) -> Result<Token<'a>> {
        let Some(t) = self.tokens.get(self.position) else {
            let end = self.source.text.len();
            return Err(self.source.at(
                "P_MDL_SYNTAX",
                Span { start: end, end },
                "unexpected end of classic text",
            ));
        };
        self.position += 1;
        Ok(t.clone())
    }

    fn root(&mut self) -> Result<(Field<'a>, Option<Field<'a>>)> {
        if !matches!(
            self.tokens.first().map(|t| &t.kind),
            Some(TokenKind::Word("Model"))
        ) || !matches!(self.tokens.get(1).map(|t| &t.kind), Some(TokenKind::Open))
        {
            return Err("P_MDL_FORMAT expected classic Model brace text".into());
        }
        let root = self.field(0)?;
        let trailing = if let Some(t) = self.tokens.get(self.position) {
            // Classic files can serialize their opaque workspace as one
            // sibling MatData record. It is not part of the Model span.
            if !matches!(t.kind, TokenKind::Word("MatData"))
                || !matches!(
                    self.tokens.get(self.position + 1).map(|token| &token.kind),
                    Some(TokenKind::Open)
                )
                || root
                    .children()
                    .is_some_and(|fields| count(fields, "MatData") != 0)
            {
                return Err(self
                    .source
                    .at("P_MDL_SYNTAX", t.span, "unexpected text after Model"));
            }
            Some(self.field(0)?)
        } else {
            None
        };
        if let Some(t) = self.tokens.get(self.position) {
            return Err(self.source.at(
                "P_MDL_SYNTAX",
                t.span,
                "unexpected text after trailing MatData",
            ));
        }
        Ok((root, trailing))
    }

    fn field(&mut self, depth: usize) -> Result<Field<'a>> {
        let token = self.next()?;
        let TokenKind::Word(key) = token.kind else {
            return Err(self.source.at(
                "P_MDL_SYNTAX",
                token.span,
                "expected classic property or group key",
            ));
        };
        if !key
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$'))
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'.'))
        {
            return Err(self.source.at(
                "P_MDL_SYNTAX",
                token.span,
                "invalid classic property or group key",
            ));
        }
        let initial = self.next()?;
        let mut value_span = initial.span;
        let value = match initial.kind {
            TokenKind::Open => {
                if depth == DEPTH_LIMIT {
                    return Err(self.source.at(
                        "P_MDL_LIMIT",
                        initial.span,
                        "classic nesting exceeds 32",
                    ));
                }
                let mut fields = Vec::new();
                while !matches!(
                    self.tokens.get(self.position).map(|t| &t.kind),
                    Some(TokenKind::Close)
                ) {
                    fields.push(self.field(depth + 1)?);
                }
                value_span.end = self.next()?.span.end;
                Value::Group(fields)
            }
            TokenKind::List => {
                let mut list_depth = 1;
                while list_depth != 0 {
                    let t = self.next()?;
                    match t.kind {
                        TokenKind::List => list_depth += 1,
                        TokenKind::EndList => list_depth -= 1,
                        TokenKind::Word(_) | TokenKind::String(_) => (),
                        _ => {
                            return Err(self.source.at(
                                "P_MDL_SYNTAX",
                                t.span,
                                "malformed classic vector",
                            ));
                        }
                    }
                    if depth + list_depth > DEPTH_LIMIT {
                        return Err(self.source.at(
                            "P_MDL_LIMIT",
                            t.span,
                            "classic nesting exceeds 32",
                        ));
                    }
                    value_span.end = t.span.end;
                }
                Value::Vector
            }
            TokenKind::Word(v) => Value::Word(v),
            TokenKind::String(mut first) => {
                let mut count = 1;
                while let Some(Token {
                    kind: TokenKind::String(s),
                    span,
                }) = self.tokens.get(self.position)
                {
                    first.push_str(s);
                    value_span.end = span.end;
                    count += 1;
                    self.position += 1;
                }
                Value::Text(first, count)
            }
            _ => {
                return Err(self.source.at(
                    "P_MDL_SYNTAX",
                    initial.span,
                    "expected classic property value",
                ));
            }
        };
        Ok(Field {
            key,
            key_span: token.span,
            span: Span {
                start: token.span.start,
                end: value_span.end,
            },
            value_span,
            value,
        })
    }
}

fn first<'f, 'a>(items: &'f [Field<'a>], key: &str) -> Option<&'f Field<'a>> {
    items.iter().find(|x| x.key == key)
}

fn value<'f, 'a>(items: &'f [Field<'a>], key: &str) -> Option<&'f str> {
    first(items, key).and_then(Field::decoded)
}

fn quoted<'f, 'a>(items: &'f [Field<'a>], key: &str) -> Option<&'f str> {
    first(items, key).and_then(Field::one_quote)
}

fn atom<'a>(items: &[Field<'a>], key: &str) -> Option<&'a str> {
    let x = first(items, key)?;
    if let Value::Word(word) = &x.value {
        Some(*word)
    } else {
        None
    }
}

fn group<'f, 'a>(items: &'f [Field<'a>], key: &str) -> Option<&'f [Field<'a>]> {
    first(items, key).and_then(Field::children)
}

fn count(items: &[Field<'_>], key: &str) -> usize {
    items.iter().filter(|x| x.key == key).count()
}

fn duplicate_core(source: &Source<'_>, items: &[Field<'_>], core: &[&str]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for f in items {
        if core.contains(&f.key) && !seen.insert(f.key) {
            return Err(source.at(
                "P_MDL_STRUCTURE",
                f.key_span,
                "duplicate recognized live property",
            ));
        }
    }
    Ok(())
}

const LIVE_BLOCK_KEYS: &[&str] = &[
    "Name",
    "SID",
    "BlockType",
    "Ports",
    "Position",
    "Value",
    "Gain",
    "SampleTime",
    "OutDataTypeStr",
    "ParamDataTypeStr",
    "Multiplication",
    "NumInputPorts",
    "SampleInput",
];
const LIVE_LINE_KEYS: &[&str] = &["Name", "SID", "SrcBlock", "SrcPort", "DstBlock", "DstPort"];

#[derive(Clone, Copy)]
struct Endpoint<'a> {
    block: Option<&'a str>,
    port: Option<u32>,
}

struct Block<'f, 'a> {
    scope: Vec<&'f str>,
    record: &'f Field<'a>,
    items: &'f [Field<'a>],
    name: &'f str,
    sid: Option<&'f str>,
    block_type: &'f str,
}

struct Edge<'f, 'a> {
    scope: Vec<&'f str>,
    line: &'f Field<'a>,
    leaf: &'f Field<'a>,
    metadata: Vec<&'f Field<'a>>,
    sid: Option<&'f str>,
    name: Option<&'f str>,
    start: Endpoint<'f>,
    end: Endpoint<'f>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Issue {
    code: &'static str,
    span: Span,
}

#[derive(Default)]
struct Scene<'f, 'a> {
    blocks: Vec<Block<'f, 'a>>,
    edges: Vec<Edge<'f, 'a>>,
    issues: Vec<Issue>,
}

fn natural(x: &str) -> Option<u32> {
    (!x.is_empty() && x.len() <= 10 && x.bytes().all(|b| b.is_ascii_digit()))
        .then(|| x.parse::<u32>().ok())
        .flatten()
        .filter(|i| *i > 0)
}

fn safe_name(x: &str) -> bool {
    x.len() <= 40
        && x.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && x.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn sensitive(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("callback")
        || lower.ends_with("fcn")
        || lower.starts_with("mask")
        || lower.contains("workspace")
        || lower.contains("script")
        || lower.contains("function")
        || lower.contains("referenceblock")
        || lower.starts_with("modelname")
        || lower.starts_with("referencedmodel")
        || lower == "userdata"
        || lower == "sourcefile"
        || lower == "filename"
        || lower == "filepath"
        || lower == "sourceblock"
        || lower == "matdata"
}

fn endpoint<'f, 'a>(fields: &'f [Field<'a>], name: &str, port: &str) -> Endpoint<'f> {
    Endpoint {
        block: value(fields, name),
        port: value(fields, port).and_then(natural),
    }
}

impl<'f, 'a> Scene<'f, 'a> {
    fn issue(&mut self, code: &'static str, f: &Field<'_>) {
        self.issues.push(Issue { code, span: f.span });
    }

    fn all_sensitive(&mut self, root: &Field<'_>) {
        if sensitive(root.key) {
            self.issue("MDL_EXECUTABLE", root);
        } else if let Some(children) = root.children() {
            for f in children {
                self.all_sensitive(f);
            }
        }
    }

    fn system(&mut self, source: &Source<'_>, sys: &'f Field<'a>, scope: &[&'f str]) -> Result<()> {
        let Some(items) = sys.children() else {
            self.issue("MDL_TOPOLOGY", sys);
            return Ok(());
        };
        duplicate_core(source, items, &["Name"])?;
        let mut names = BTreeSet::new();
        let mut sids = BTreeSet::new();
        for f in items {
            match f.key {
                "Block" => {
                    if self.blocks.len() == BLOCK_LIMIT {
                        return Err(source.at("P_MDL_LIMIT", f.span, "live block limit exceeded"));
                    }
                    let body = f.children().ok_or_else(|| {
                        source.at("P_MDL_STRUCTURE", f.span, "live Block must be a group")
                    })?;
                    duplicate_core(source, body, LIVE_BLOCK_KEYS)?;
                    let name = value(body, "Name")
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            source.at("P_MDL_STRUCTURE", f.span, "live Block requires Name")
                        })?;
                    let block_type = value(body, "BlockType")
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            source.at("P_MDL_STRUCTURE", f.span, "live Block requires BlockType")
                        })?;
                    let sid = value(body, "SID");
                    if !names.insert(name) || sid.is_some_and(|n| !sids.insert(n)) {
                        return Err(source.at(
                            "P_MDL_STRUCTURE",
                            f.span,
                            "duplicate live Name or SID in System",
                        ));
                    }
                    self.blocks.push(Block {
                        scope: scope.to_vec(),
                        record: f,
                        items: body,
                        name,
                        sid,
                        block_type,
                    });
                    if !safe_name(name) || sid.is_some_and(|s| natural(s).is_none()) {
                        self.issue("MDL_NAME", f);
                    }
                    if !matches!(block_type, "Constant" | "Gain" | "Scope") {
                        self.issue("MDL_BLOCK", f);
                    }
                    for child in body.iter().filter(|p| p.key == "System") {
                        let mut nest = scope.to_vec();
                        nest.push(name);
                        self.issue("MDL_TOPOLOGY", child);
                        self.system(source, child, &nest)?;
                    }
                }
                "Line" => self.line(source, scope, f)?,
                _ => (),
            }
        }
        Ok(())
    }

    fn line(&mut self, source: &Source<'_>, scope: &[&'f str], line: &'f Field<'a>) -> Result<()> {
        let Some(items) = line.children() else {
            self.issue("MDL_TOPOLOGY", line);
            return Ok(());
        };
        let lineage = Lineage {
            line,
            scope,
            from: Endpoint {
                block: None,
                port: None,
            },
            entries: &[],
        };
        self.leaves(source, &lineage, line, items)
    }

    fn leaves(
        &mut self,
        source: &Source<'_>,
        earlier: &Lineage<'_, 'f, 'a>,
        leaf: &'f Field<'a>,
        fields: &'f [Field<'a>],
    ) -> Result<()> {
        duplicate_core(source, fields, LIVE_LINE_KEYS)?;
        let local = endpoint(fields, "SrcBlock", "SrcPort");
        let from = Endpoint {
            block: local.block.or(earlier.from.block),
            port: if first(fields, "SrcPort").is_some() {
                local.port
            } else {
                earlier.from.port
            },
        };
        let to = endpoint(fields, "DstBlock", "DstPort");
        let mut entries = earlier.entries.to_vec();
        entries.extend(fields.iter().filter(|x| x.key != "Branch"));
        let branches = fields
            .iter()
            .filter(|x| x.key == "Branch")
            .collect::<Vec<_>>();
        if !branches.is_empty() {
            self.issue("MDL_TOPOLOGY", leaf);
        }
        if branches.is_empty()
            || first(fields, "DstBlock").is_some()
            || first(fields, "DstPort").is_some()
        {
            if self.edges.len() == EDGE_LIMIT {
                return Err(source.at("P_MDL_LIMIT", leaf.span, "live edge limit exceeded"));
            }
            let parent_fields = earlier.line.children().unwrap_or_default();
            self.edges.push(Edge {
                scope: earlier.scope.to_vec(),
                line: earlier.line,
                leaf,
                metadata: entries.clone(),
                sid: value(fields, "SID").or_else(|| value(parent_fields, "SID")),
                name: value(fields, "Name").or_else(|| value(parent_fields, "Name")),
                start: from,
                end: to,
            });
            if from.block.is_none()
                || to.block.is_none()
                || from.port.is_none()
                || to.port.is_none()
            {
                self.issue("MDL_PORT", leaf);
            }
        }
        for branch in branches {
            if let Some(items) = branch.children() {
                self.leaves(
                    source,
                    &Lineage {
                        line: earlier.line,
                        scope: earlier.scope,
                        from,
                        entries: &entries,
                    },
                    branch,
                    items,
                )?;
            } else {
                self.issue("MDL_TOPOLOGY", branch);
            }
        }
        Ok(())
    }
}

struct Lineage<'s, 'f, 'a> {
    line: &'f Field<'a>,
    scope: &'s [&'f str],
    from: Endpoint<'f>,
    entries: &'s [&'f Field<'a>],
}

fn allowed_direct(fields: &[Field<'_>], names: &[&str]) -> bool {
    fields.iter().all(|f| names.contains(&f.key))
}

fn exact_text(fields: &[Field<'_>], key: &str, expected: &str) -> bool {
    count(fields, key) == 1 && quoted(fields, key) == Some(expected)
}

fn exact_atom(fields: &[Field<'_>], key: &str, expected: &str) -> bool {
    count(fields, key) == 1 && atom(fields, key) == Some(expected)
}

fn exact_group<'f, 'a>(fields: &'f [Field<'a>], key: &str) -> Option<&'f [Field<'a>]> {
    if count(fields, key) == 1 {
        group(fields, key)
    } else {
        None
    }
}

fn decimal(raw: &str) -> Option<f64> {
    let bytes = raw.as_bytes();
    let mut i = usize::from(bytes.first().is_some_and(|b| matches!(b, b'+' | b'-')));
    let mut seen = false;
    let mut nonzero = false;
    while let Some(d) = bytes.get(i).copied().filter(u8::is_ascii_digit) {
        seen = true;
        nonzero |= d != b'0';
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        while let Some(d) = bytes.get(i).copied().filter(u8::is_ascii_digit) {
            seen = true;
            nonzero |= d != b'0';
            i += 1;
        }
    }
    if !seen {
        return None;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if start == i {
            return None;
        }
    }
    if i != bytes.len() {
        return None;
    }
    raw.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && (!nonzero || *x != 0.))
}

fn vector_i32(raw: &str) -> Option<Vec<i32>> {
    let inner = raw.strip_prefix('[')?.strip_suffix(']')?.trim();
    let mut vals = Vec::new();
    for comma_chunk in inner.split(',') {
        if comma_chunk.trim().is_empty() {
            return None;
        }
        for val in comma_chunk.split_ascii_whitespace() {
            if vals.len() == 8 {
                return None;
            }
            vals.push(val.parse().ok()?);
        }
    }
    Some(vals)
}

struct Clock {
    step: f64,
    stop: f64,
}

fn clock(src: &Source<'_>, items: &[Field<'_>]) -> Option<Clock> {
    let configurations = exact_group(items, "Array")?;
    if !allowed_direct(
        configurations,
        &["Type", "Dimension", "Simulink.ConfigSet", "PropName"],
    ) || !exact_text(configurations, "Type", "Handle")
        || !exact_atom(configurations, "Dimension", "1")
        || !exact_text(configurations, "PropName", "ConfigurationSets")
    {
        return None;
    }
    let selected = exact_group(items, "Simulink.ConfigSet")?;
    let definition = exact_group(configurations, "Simulink.ConfigSet")?;
    let id = atom(definition, "$ObjectID").and_then(natural)?;
    if count(definition, "$ObjectID") != 1
        || count(selected, "$ObjectID") != 1
        || id != atom(selected, "$ObjectID").and_then(natural)?
        || !allowed_direct(selected, &["$PropName", "$ObjectID"])
        || !exact_text(selected, "$PropName", "ActiveConfigurationSet")
        || !allowed_direct(definition, &["$ObjectID", "Version", "Array", "Name"])
        || !exact_text(definition, "Version", "1.11.1")
        || !exact_text(definition, "Name", "Configuration")
    {
        return None;
    }
    let components = exact_group(definition, "Array")?;
    if !allowed_direct(
        components,
        &["Type", "Dimension", "Simulink.SolverCC", "PropName"],
    ) || !exact_text(components, "Type", "Handle")
        || !exact_atom(components, "Dimension", "1")
        || !exact_text(components, "PropName", "Components")
    {
        return None;
    }
    let solver = exact_group(components, "Simulink.SolverCC")?;
    if !allowed_direct(
        solver,
        &[
            "$ObjectID",
            "Version",
            "Components",
            "StartTime",
            "StopTime",
            "FixedStep",
            "SolverMode",
            "ConcurrentTasks",
            "SolverName",
            "Solver",
        ],
    ) || count(solver, "$ObjectID") != 1
        || atom(solver, "$ObjectID").and_then(natural)? == id
        || !exact_text(solver, "Version", "1.11.1")
        || !exact_text(solver, "SolverMode", "SingleTasking")
        || !exact_atom(solver, "ConcurrentTasks", "off")
        || !exact_text(solver, "SolverName", "FixedStepDiscrete")
        || !(1..=2).contains(&count(solver, "Solver"))
        || solver
            .iter()
            .filter(|x| x.key == "Solver")
            .any(|x| x.one_quote() != Some("FixedStepDiscrete"))
    {
        return None;
    }
    if let Some(f) = first(solver, "Components")
        && (count(solver, "Components") != 1
            || !f
                .vector(src)
                .and_then(|s| s.strip_prefix('[')?.strip_suffix(']'))
                .is_some_and(|s| s.trim().is_empty()))
    {
        return None;
    }
    let mut times = [0.; 3];
    for (k, key) in ["StartTime", "FixedStep", "StopTime"].iter().enumerate() {
        if count(solver, key) != 1 {
            return None;
        }
        times[k] = decimal(quoted(solver, key)?)?;
    }
    let [initial, step, stop] = times;
    let intervals = stop / step;
    (initial == 0.
        && step > 0.
        && (1. ..=1024.).contains(&intervals)
        && intervals.fract() == 0.
        && (intervals * step).to_bits() == stop.to_bits())
    .then_some(Clock { step, stop })
}

fn note_unknown(scene: &mut Scene<'_, '_>, fields: &[Field<'_>], allowed: &[&str]) {
    for f in fields {
        if !allowed.contains(&f.key) && !sensitive(f.key) {
            scene.issue("MDL_METADATA", f);
        }
    }
}

struct Role<'a> {
    name: &'a str,
    kind: &'static str,
    numeric: Option<f64>,
    sid: Option<&'a str>,
}

struct Profile<'a> {
    clock: Clock,
    roles: [Role<'a>; 3],
}

fn block_profile<'f>(
    scene: &mut Scene<'f, '_>,
    source: &Source<'_>,
    b: &Block<'f, '_>,
    timing: Option<&Clock>,
) -> Option<Role<'f>> {
    let items = b.items;
    if !safe_name(b.name)
        || quoted(items, "Name") != Some(b.name)
        || (first(items, "SID").is_some() && b.sid.and_then(natural).is_none())
    {
        scene.issue("MDL_NAME", b.record);
    }
    if atom(items, "BlockType") != Some(b.block_type) {
        scene.issue("MDL_BLOCK", b.record);
    }
    if let Some(layout) = first(items, "Position")
        && !layout
            .vector(source)
            .and_then(vector_i32)
            .is_some_and(|v| v.len() == 4 && v[0] <= v[2] && v[1] <= v[3])
    {
        scene.issue("MDL_METADATA", layout);
    }
    let (kind, field, port_schema, allowed) = match b.block_type {
        "Constant" => (
            "constant",
            Some("Value"),
            &[0, 1][..],
            &[
                "Name",
                "SID",
                "BlockType",
                "Position",
                "Ports",
                "Value",
                "SampleTime",
                "OutDataTypeStr",
            ][..],
        ),
        "Gain" => (
            "gain",
            Some("Gain"),
            &[1, 1][..],
            &[
                "Name",
                "SID",
                "BlockType",
                "Position",
                "Ports",
                "Gain",
                "SampleTime",
                "OutDataTypeStr",
                "ParamDataTypeStr",
                "Multiplication",
            ][..],
        ),
        "Scope" => (
            "scope",
            None,
            &[1][..],
            &[
                "Name",
                "SID",
                "BlockType",
                "Position",
                "Ports",
                "NumInputPorts",
                "SampleTime",
                "SampleInput",
            ][..],
        ),
        _ => return None,
    };
    note_unknown(scene, items, allowed);
    if let Some(p) = first(items, "Ports") {
        if p.vector(source).and_then(vector_i32).as_deref() != Some(port_schema) {
            scene.issue("MDL_PORT", p);
        }
    } else if kind == "scope" {
        scene.issue("MDL_PORT", b.record);
    }
    let Some(author_time) = quoted(items, "SampleTime").and_then(decimal) else {
        scene.issue("MDL_CONFIG", b.record);
        return None;
    };
    if match kind {
        "gain" => author_time != -1.,
        _ => timing.is_some_and(|t| author_time.to_bits() != t.step.to_bits()),
    } {
        scene.issue("MDL_CONFIG", first(items, "SampleTime").unwrap_or(b.record));
    }
    if kind != "scope" && !exact_text(items, "OutDataTypeStr", "double") {
        scene.issue(
            "MDL_SIGNAL",
            first(items, "OutDataTypeStr").unwrap_or(b.record),
        );
    }
    if kind == "gain"
        && (!exact_text(items, "ParamDataTypeStr", "Inherit: Same as input")
            || !exact_text(items, "Multiplication", "Element-wise(K.*u)"))
    {
        scene.issue("MDL_SIGNAL", b.record);
    }
    if kind == "scope" {
        if !exact_text(items, "NumInputPorts", "1") {
            scene.issue(
                "MDL_PORT",
                first(items, "NumInputPorts").unwrap_or(b.record),
            );
        }
        if first(items, "SampleInput").is_some() && !exact_atom(items, "SampleInput", "on") {
            scene.issue(
                "MDL_CONFIG",
                first(items, "SampleInput").unwrap_or(b.record),
            );
        }
    }
    let numeric = field.and_then(|k| quoted(items, k)).and_then(decimal);
    if let Some(field) = field
        && numeric.is_none()
    {
        scene.issue("MDL_PARAMETER", first(items, field).unwrap_or(b.record));
    }
    Some(Role {
        name: b.name,
        kind,
        numeric,
        sid: b.sid,
    })
}

// Work with a separate borrowed block inventory while annotating issues;
// the inspection never swaps/reorders the source inventory.
fn profile<'f>(
    source: &Source<'_>,
    root: &'f Field<'_>,
    root_items: &[Field<'_>],
    scene: &mut Scene<'f, '_>,
    blocks: &[Block<'f, '_>],
) -> Option<Profile<'f>> {
    note_unknown(
        scene,
        root_items,
        &[
            "Name",
            "Version",
            "SavedCharacterEncoding",
            "Array",
            "Simulink.ConfigSet",
            "System",
        ],
    );
    let model_name = quoted(root_items, "Name");
    if !model_name.is_some_and(safe_name)
        || !exact_atom(root_items, "Version", "7.8")
        || !exact_text(root_items, "SavedCharacterEncoding", "UTF-8")
    {
        scene.issue("MDL_DIALECT", root);
    }
    let timing = clock(source, root_items);
    if timing.is_none() {
        scene.issue("MDL_CONFIG", first(root_items, "Array").unwrap_or(root));
    }
    if let Some(top) = exact_group(root_items, "System") {
        note_unknown(scene, top, &["Name", "Block", "Line"]);
        if quoted(top, "Name") != model_name || count(top, "Name") != 1 {
            scene.issue("MDL_TOPOLOGY", first(root_items, "System").unwrap_or(root));
        }
    } else {
        scene.issue("MDL_TOPOLOGY", root);
    }
    let mut roles = [None, None, None];
    if blocks.len() != 3 || scene.edges.len() != 2 || blocks.iter().any(|b| !b.scope.is_empty()) {
        scene.issue("MDL_TOPOLOGY", first(root_items, "System").unwrap_or(root));
    }
    for b in blocks {
        if let Some(r) = block_profile(scene, source, b, timing.as_ref()) {
            let slot = match r.kind {
                "constant" => 0,
                "gain" => 1,
                _ => 2,
            };
            if roles[slot].replace(r).is_some() {
                scene.issue("MDL_TOPOLOGY", b.record);
            }
        }
    }
    // Defer additions until the immutable edge inventory is finished.
    let mut edge_issues = Vec::new();
    let mut actual = Vec::new();
    for e in &scene.edges {
        let fields = e.leaf.children().unwrap_or_default();
        if !allowed_direct(fields, &["SrcBlock", "SrcPort", "DstBlock", "DstPort"]) {
            edge_issues.push(Issue {
                code: "MDL_METADATA",
                span: e.leaf.span,
            });
        }
        if !e.scope.is_empty() || e.line.span != e.leaf.span {
            edge_issues.push(Issue {
                code: "MDL_TOPOLOGY",
                span: e.leaf.span,
            });
        }
        let (a, z) = (quoted(fields, "SrcBlock"), quoted(fields, "DstBlock"));
        if atom(fields, "SrcPort") != Some("1")
            || atom(fields, "DstPort") != Some("1")
            || !a.is_some_and(|name| blocks.iter().any(|b| b.name == name && b.scope == e.scope))
            || !z.is_some_and(|name| blocks.iter().any(|b| b.name == name && b.scope == e.scope))
        {
            edge_issues.push(Issue {
                code: "MDL_PORT",
                span: e.leaf.span,
            });
        }
        if let (Some(a), Some(z)) = (a, z) {
            actual.push((a, z));
        }
    }
    scene.issues.extend(edge_issues);
    let [Some(a), Some(m), Some(z)] = roles else {
        scene.issue("MDL_TOPOLOGY", first(root_items, "System").unwrap_or(root));
        return None;
    };
    if actual.len() != 2
        || !actual.contains(&(a.name, m.name))
        || !actual.contains(&(m.name, z.name))
    {
        scene.issue("MDL_TOPOLOGY", first(root_items, "System").unwrap_or(root));
    }
    if let (Some(constant), Some(gain)) = (a.numeric, m.numeric) {
        let scale = constant * gain;
        if !scale.is_finite() || (scale == 0. && constant != 0. && gain != 0.) {
            scene.issue("MDL_PARAMETER", first(root_items, "System").unwrap_or(root));
        }
    }
    timing.map(|clock| Profile {
        clock,
        roles: [a, m, z],
    })
}

fn capped(out: &mut String, s: &str) -> Result<()> {
    if s.len() > REPORT_LIMIT.saturating_sub(out.len()) {
        return Err("P_MDL_LIMIT report exceeds 1048576 bytes".into());
    }
    out.push_str(s);
    Ok(())
}
fn opt(s: Option<&str>) -> String {
    s.map_or_else(|| "null".into(), quote)
}
fn string_list(xs: &[&str]) -> String {
    let body = xs.iter().map(|v| quote(v)).collect::<Vec<_>>().join(",");
    format!("[{body}]")
}
fn end_json(e: Endpoint<'_>) -> String {
    let port = e.port.map_or_else(|| "null".into(), |p| p.to_string());
    format!(r#"{{"block":{},"port":{port}}}"#, opt(e.block))
}

fn metadata<'f, 'a: 'f>(
    out: &mut String,
    source: &Source<'_>,
    values: impl Iterator<Item = &'f Field<'a>>,
) -> Result<()> {
    capped(out, "[")?;
    for (i, field) in values.enumerate() {
        if i != 0 {
            capped(out, ",")?;
        }
        let raw = if sensitive(field.key)
            || matches!(field.value, Value::Group(_))
            || field.value_span.end - field.value_span.start > TOKEN_BYTES
        {
            None
        } else {
            Some(source.raw(field.value_span))
        };
        capped(
            out,
            &format!(
                r#"{{"key":{},"raw":{},"span":{}}}"#,
                quote(field.key),
                opt(raw),
                source.span_json(field.span)
            ),
        )?;
    }
    capped(out, "]")
}

#[derive(Debug)]
struct Native {
    project: String,
    mapping: String,
}

fn native(p: &Profile<'_>) -> Result<Native> {
    let [a, m, z] = &p.roles;
    let v = a
        .numeric
        .ok_or("P_MDL_PROJECT constant scalar lost before projection")?;
    let gain = m
        .numeric
        .ok_or("P_MDL_PROJECT gain scalar lost before projection")?;
    let mut graph = format!(
        "ruat-graph 1\ntime {} {}\nsolver discrete\n",
        p.clock.step, p.clock.stop
    );
    let _ = writeln!(graph, "block {} constant 1 {v}", a.name);
    let _ = writeln!(graph, "block {} gain 1 {gain}", m.name);
    let _ = writeln!(graph, "block {} scope 1", z.name);
    let _ = writeln!(graph, "wire {}.0 {}.0", a.name, m.name);
    let _ = writeln!(graph, "wire {}.0 {}.0", m.name, z.name);
    let project_error = |why| format!("P_MDL_PROJECT {why}");
    let doc = GraphDocument::import_graph(&graph).map_err(project_error)?;
    let project = EngineeringProject::from_canvas(&doc).map_err(project_error)?;
    if project.canvas_check() != CanvasCheck::Matched {
        return Err("P_MDL_PROJECT native Model and Canvas do not match".into());
    }
    let project = project.encode();
    let mut map = String::from(r#"{"mapping":["#);
    for (i, role) in p.roles.iter().enumerate() {
        let node = doc
            .nodes()
            .find(|n| n.name == role.name)
            .ok_or("P_MDL_PROJECT native block ID missing from projection")?;
        if node.id.0 as usize != i + 1 {
            return Err("P_MDL_PROJECT native block order changed".into());
        }
        if i != 0 {
            map.push(',');
        }
        let _ = write!(
            map,
            r#"{{"name":{},"sid":{},"native_name":{},"native_node_id":{}}}"#,
            quote(role.name),
            opt(role.sid),
            quote(&node.name),
            node.id.0
        );
    }
    map.push_str(r#"],"layout":"native_grid","source_metadata":"report_only"}"#);
    Ok(Native {
        project,
        mapping: map,
    })
}

fn report(
    source: &Source<'_>,
    root: &Field<'_>,
    items: &[Field<'_>],
    scene: &Scene<'_, '_>,
    native: Option<&Native>,
    trailing: Option<&Field<'_>>,
) -> Result<String> {
    let mut out = String::new();
    let status = if native.is_some() {
        "supported"
    } else {
        "inspect_only"
    };
    capped(
        &mut out,
        &format!(
            concat!(
                r#"{{"schema":"ruat-model-exchange/1","operation":"inspect","status":"{status}","wire_format":"mdl_classic","#,
                r#""source_bytes":{},"bom":{},"model":{{"name":{},"version":{},"encoding":{},"span":{},"metadata":"#,
            ),
            source.text.len(),
            source.bom,
            opt(value(items, "Name")),
            opt(value(items, "Version")),
            opt(value(items, "SavedCharacterEncoding")),
            source.span_json(root.span),
            status = status
        ),
    )?;
    metadata(&mut out, source, items.iter().chain(trailing))?;
    capped(&mut out, "},\"blocks\":[")?;
    for (i, block) in scene.blocks.iter().enumerate() {
        if i != 0 {
            capped(&mut out, ",")?;
        }
        let raw = |key| {
            first(block.items, key)
                .map(|f| source.raw(f.value_span))
                .filter(|s| s.len() <= TOKEN_BYTES)
        };
        capped(
            &mut out,
            &format!(
                r#"{{"scope":{},"sid":{},"name":{},"block_type":{},"ports_raw":{},"position_raw":{},"span":{},"metadata":"#,
                string_list(&block.scope),
                opt(block.sid),
                quote(block.name),
                quote(block.block_type),
                opt(raw("Ports")),
                opt(raw("Position")),
                source.span_json(block.record.span)
            ),
        )?;
        metadata(&mut out, source, block.items.iter())?;
        capped(&mut out, "}")?;
    }
    capped(&mut out, "],\"edges\":[")?;
    for (i, e) in scene.edges.iter().enumerate() {
        if i != 0 {
            capped(&mut out, ",")?;
        }
        capped(
            &mut out,
            &format!(
                r#"{{"scope":{},"sid":{},"name":{},"source":{},"destination":{},"line_span":{},"span":{},"metadata":"#,
                string_list(&e.scope),
                opt(e.sid),
                opt(e.name),
                end_json(e.start),
                end_json(e.end),
                source.span_json(e.line.span),
                source.span_json(e.leaf.span)
            ),
        )?;
        metadata(&mut out, source, e.metadata.iter().copied())?;
        capped(&mut out, "}")?;
    }
    capped(&mut out, "],\"issues\":[")?;
    for (i, issue) in scene.issues.iter().enumerate() {
        if i != 0 {
            capped(&mut out, ",")?;
        }
        capped(
            &mut out,
            &format!(
                r#"{{"code":{},"span":{}}}"#,
                quote(issue.code),
                source.span_json(issue.span)
            ),
        )?;
    }
    capped(&mut out, "],\"conversion\":")?;
    capped(&mut out, native.map_or("null", |p| p.mapping.as_str()))?;
    capped(&mut out, "}")?;
    Ok(out)
}

/// The fully validated source report and, when strictly eligible, a native
/// Model + Canvas envelope. Both remain inert until a separate native run.
#[derive(Debug)]
pub struct Mdl {
    source_bytes: usize,
    inspection: String,
    conversion: Option<Native>,
}

impl Mdl {
    pub fn decode(input: &[u8]) -> Result<Self> {
        let source = Source::new(input)?;
        // Classify a nonclassic root before examining any foreign syntax.
        let mut lead = &source.text[source.start()..];
        loop {
            lead = lead.trim_start_matches([' ', '\t', '\r', '\n']);
            if !lead.starts_with('#') {
                break;
            }
            lead = lead.split_once('\n').map_or("", |(_, after)| after);
        }
        if !lead
            .strip_prefix("Model")
            .and_then(|s| s.as_bytes().first())
            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'{' | b'#'))
        {
            return Err("P_MDL_FORMAT expected classic Model brace text".into());
        }
        let mut parser = Parser {
            source: &source,
            tokens: tokenize(&source)?,
            position: 0,
        };
        let (root, trailing) = parser.root()?;
        let items = root
            .children()
            .ok_or("P_MDL_FORMAT expected classic Model brace text")?;
        duplicate_core(
            &source,
            items,
            &["Name", "Version", "SavedCharacterEncoding"],
        )?;
        let mut scene = Scene::default();
        scene.all_sensitive(&root);
        if let Some(t) = &trailing {
            scene.issue("MDL_EXECUTABLE", t);
        }
        for system in items.iter().filter(|x| x.key == "System") {
            scene.system(&source, system, &[])?;
        }
        let blocks = std::mem::take(&mut scene.blocks);
        let profile = profile(&source, &root, items, &mut scene, &blocks);
        scene.blocks = blocks;
        scene
            .issues
            .sort_by_key(|x| (x.span.start, x.span.end, x.code));
        scene.issues.dedup();
        let conversion = if scene.issues.is_empty() {
            let p = profile.ok_or("P_MDL_PROJECT eligible source lacks a projection")?;
            Some(native(&p)?)
        } else {
            None
        };
        let inspection = report(
            &source,
            &root,
            items,
            &scene,
            conversion.as_ref(),
            trailing.as_ref(),
        )?;
        Ok(Self {
            source_bytes: input.len(),
            inspection,
            conversion,
        })
    }

    pub fn inspection(&self) -> &str {
        &self.inspection
    }

    /// Return the canonical native archive and its deterministic import report.
    /// The caller uses the existing new-only writer; this does not access files.
    pub fn into_import(self) -> Result<(String, String)> {
        let p = self
            .conversion
            .ok_or("P_MDL_UNSUPPORTED valid classic MDL is inspect-only")?;
        let report = format!(
            concat!(
                r#"{{"schema":"ruat-model-exchange/1","operation":"import","status":"imported","wire_format":"mdl_classic","#,
                r#""source_bytes":{},"project_bytes":{},"project_format":"ruat-workbench 1","conversion":{}}}"#,
            ),
            self.source_bytes,
            p.project.len(),
            p.mapping
        );
        Ok((p.project, report))
    }
}
