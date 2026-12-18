//! No general XML support. Only the shallow, attribute-only lexical shape of
//! the two bootstrap documents; namespaces, roles and links are not verified.
//! All byte offsets refer to the original member, including an optional BOM.
use std::ops::Range;

const PART: usize = 16_384;
const TOKEN: usize = 4_096;
const ATTRS: usize = 4;
// Up to one default and one override per carrier entry. No recursion: at
// most 1 declaration + 2 * (1 + CHILDREN) tags, and only whitespace gaps.
const CHILDREN: usize = 128;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Fault {
    pub at: usize,
    pub reason: &'static str,
}

type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug)]
pub(super) struct Atom<'a> {
    pub at: usize,
    pub text: &'a str,
}

#[derive(Debug)]
pub(super) struct Attr<'a> {
    pub name: Atom<'a>,
    pub value: Atom<'a>,
}

#[derive(Debug)]
pub(super) struct Element<'a> {
    pub name: Atom<'a>,
    pub attrs: Vec<Attr<'a>>,
    pub opening: Range<usize>,
    pub closing: Option<Range<usize>>,
}

#[derive(Debug)]
pub(super) struct Document<'a> {
    pub declaration: Option<Range<usize>>,
    pub root: Element<'a>,
    pub children: Vec<Element<'a>>,
}

struct Cursor<'a> {
    src: &'a str,
    pos: usize,
}

fn ws(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\r' | b'\t')
}

fn initial(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

impl<'a> Cursor<'a> {
    fn error(&self, reason: &'static str) -> Fault {
        Fault {
            at: self.pos,
            reason,
        }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn take(&mut self, s: &str) -> bool {
        if !self.rest().starts_with(s) {
            return false;
        }
        self.pos += s.len();
        true
    }

    fn gap(&mut self) -> bool {
        let old = self.pos;
        while self.rest().as_bytes().first().is_some_and(|b| ws(*b)) {
            self.pos += 1;
        }
        self.pos != old
    }

    fn bound(&self, start: usize) -> Result<()> {
        if self.pos - start > TOKEN {
            return Err(Fault {
                at: start,
                reason: "xml-token-limit",
            });
        }
        Ok(())
    }

    fn between(&mut self) -> Result<()> {
        let at = self.pos;
        self.gap();
        self.bound(at)?;
        if self.rest().starts_with('&') {
            return Err(self.error("xml-outside-profile:entity"));
        }
        Ok(())
    }

    fn name(&mut self, attr: bool) -> Result<Atom<'a>> {
        let at = self.pos;
        if self.rest().as_bytes().first().is_some_and(|b| initial(*b)) {
            self.pos += 1;
            while self
                .rest()
                .as_bytes()
                .first()
                .is_some_and(|b| initial(*b) || b.is_ascii_digit() || matches!(b, b'-' | b'.'))
            {
                self.pos += 1;
            }
        }
        if self.rest().starts_with(':') {
            return Err(self.error(if attr {
                "prefixed-attribute-not-allowed"
            } else {
                "prefixed-element-not-allowed"
            }));
        }
        if self.pos == at {
            return Err(self.error("xml-name"));
        }
        self.bound(at)?;
        Ok(Atom {
            at,
            text: &self.src[at..self.pos],
        })
    }

    fn value(&mut self) -> Result<Atom<'a>> {
        let quote = if self.take("'") {
            '\''
        } else if self.take("\"") {
            '"'
        } else {
            return Err(self.error("xml-quote"));
        };
        let at = self.pos;
        for ch in self.rest().chars() {
            if ch == quote {
                let text = &self.src[at..self.pos];
                self.pos += 1;
                return Ok(Atom { at, text });
            }
            // Reject would-be escapes and XML attribute normalization.
            if ch == '&' {
                return Err(self.error("xml-outside-profile:entity"));
            }
            if ch < ' ' || matches!(ch, '<' | '\u{fffe}' | '\u{ffff}') {
                return Err(self.error("xml-attribute-character"));
            }
            self.pos += ch.len_utf8();
            self.bound(at)?;
        }
        Err(self.error("xml-quote"))
    }

    fn attrs(&mut self) -> Result<Vec<Attr<'a>>> {
        let mut attrs: Vec<Attr<'a>> = Vec::new();
        while self.gap() && !self.rest().starts_with(['>', '/', '?']) {
            let name = self.name(true)?;
            if attrs.iter().any(|a| a.name.text == name.text) {
                return Err(Fault {
                    at: name.at,
                    reason: "duplicate-attribute",
                });
            }
            if attrs.len() == ATTRS {
                return Err(Fault {
                    at: name.at,
                    reason: "xml-attribute-limit",
                });
            }
            self.gap();
            if !self.take("=") {
                return Err(self.error("xml-attribute-equals"));
            }
            self.gap();
            attrs.push(Attr {
                name,
                value: self.value()?,
            });
        }
        Ok(attrs)
    }

    fn declaration(&mut self) -> Result<Option<Range<usize>>> {
        let at = self.pos;
        if !self.take("<?xml") {
            return Ok(None);
        }
        let fields = self.attrs()?;
        let mut iter = fields
            .iter()
            .map(|a| (a.name.text, a.value.text))
            .peekable();
        let valid_version = iter.next() == Some(("version", "1.0"));
        let valid_encoding = iter
            .next_if(|(k, _)| *k == "encoding")
            .is_none_or(|(_, v)| v.eq_ignore_ascii_case("UTF-8"));
        let valid_standalone = iter
            .next_if(|(k, _)| *k == "standalone")
            .is_none_or(|(_, v)| matches!(v, "yes" | "no"));
        if !(valid_version
            && valid_encoding
            && valid_standalone
            && iter.next().is_none()
            && self.take("?>"))
        {
            return Err(Fault {
                at,
                reason: "xml-declaration",
            });
        }
        self.bound(at)?;
        Ok(Some(at..self.pos))
    }

    fn open(&mut self) -> Result<(Element<'a>, bool)> {
        let at = self.pos;
        if self.rest().starts_with("<!DOCTYPE") {
            return Err(self.error("xml-outside-profile:doctype"));
        }
        if self.rest().starts_with("<!") || self.rest().starts_with("<?") {
            return Err(self.error("xml-outside-profile:markup"));
        }
        if !self.take("<") {
            return Err(self.error("xml-element"));
        }
        let name = self.name(false)?;
        let attrs = self.attrs()?;
        let empty = self.take("/>");
        if !empty && !self.take(">") {
            return Err(self.error("xml-start-tag"));
        }
        self.bound(at)?;
        Ok((
            Element {
                name,
                attrs,
                opening: at..self.pos,
                closing: None,
            },
            empty,
        ))
    }

    fn close(&mut self, element: &mut Element<'_>) -> Result<()> {
        let at = self.pos;
        if !self.take("</") || self.name(false)?.text != element.name.text {
            return Err(Fault {
                at,
                reason: "xml-mismatched-close",
            });
        }
        self.gap();
        if !self.take(">") {
            return Err(self.error("xml-end-tag"));
        }
        self.bound(at)?;
        element.closing = Some(at..self.pos);
        Ok(())
    }
}

/// Return only a complete lexical document; do not expose an accepted prefix.
pub(super) fn parse(bytes: &[u8]) -> Result<Document<'_>> {
    if bytes.len() > PART {
        return Err(Fault {
            at: PART,
            reason: "part-input-byte-limit",
        });
    }
    let src = std::str::from_utf8(bytes).map_err(|e| Fault {
        at: e.valid_up_to(),
        reason: "xml-utf8",
    })?;
    let mut c = Cursor { src, pos: 0 };
    c.take("\u{feff}");
    let declaration = c.declaration()?;
    // Outside-root XML S is padding, not a text token; bounded by PART.
    c.gap();
    let (mut root, empty) = c.open()?;
    let mut children = Vec::new();
    if !empty {
        c.between()?;
        while !c.rest().starts_with("</") {
            if children.len() == CHILDREN {
                return Err(c.error("xml-child-limit"));
            }
            let (mut child, short) = c.open()?;
            if !short {
                c.between()?;
                c.close(&mut child)?;
            }
            children.push(child);
            c.between()?;
        }
        c.close(&mut root)?;
    }
    c.gap();
    if !c.rest().is_empty() {
        return Err(c.error("xml-trailing-structure"));
    }
    Ok(Document {
        declaration,
        root,
        children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independent synthetic UTF-8 fixture: offsets are bytes, not chars,
    // including the BOM and any whitespace following the declaration.
    const BASE: &str =
        "<Types xmlns='urn:ruat'><Default Extension='é' ContentType='x/y' /></Types>\n";

    #[test]
    fn original_spans_with_and_without_prolog() {
        let cases = [
            ("", 0),
            ("\u{feff}", 3),
            ("<?xml version='1.0'?>", 21),
            ("<?xml version=\"1.0\" encoding=\"UTF-8\"?>", 38),
            ("<?xml version='1.0' standalone='yes'?>", 38),
            ("<?xml version='1.0' standalone='no'?>", 37),
            (
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
                57,
            ),
            (
                "\u{feff}<?xml\tversion = '1.0'\nencoding='utf-8' standalone = \"no\" ?>\n",
                63,
            ),
        ];
        for (prefix, n) in cases {
            let xml = format!("{prefix}{BASE}");
            let d = parse(xml.as_bytes()).unwrap();
            assert_eq!(
                d.declaration,
                prefix
                    .find("<?")
                    .map(|start| start..prefix.trim_end().len())
            );
            assert_eq!(d.root.name.text, "Types");
            assert_eq!(d.root.name.at, n + 1);
            assert_eq!(d.root.opening, n..n + 24);
            assert_eq!(d.root.closing, Some(n + 68..n + 76));
            assert_eq!(d.children.len(), 1);
            let child = &d.children[0];
            assert_eq!(child.opening, n + 24..n + 68);
            assert_eq!(child.closing, None);
            for (a, start, end, expected) in [
                (&d.root.attrs[0], 14, 22, "urn:ruat"),
                (&child.attrs[0], 44, 46, "é"),
                (&child.attrs[1], 61, 64, "x/y"),
            ] {
                assert_eq!(a.value.at, n + start);
                assert_eq!(a.value.text, expected);
                assert_eq!(a.value.text.as_ptr(), xml[n + start..n + end].as_ptr());
            }
        }
    }

    #[test]
    fn refuse_noncanonical_prolog_and_extra_markup() {
        for prefix in [
            "<?xml version='1.1'?>",
            "<?xml encoding='UTF-8'?>",
            "<?xml version='1.0' encoding='US-ASCII'?>",
            "<?xml version='1.0' standalone='Yes'?>",
            "<?xml version='1.0' standalone='no' encoding='UTF-8'?>",
            "<?xml version='1.0' standalone='yes' standalone='yes'?>",
            " <?xml version='1.0'?>",
            "<?xml version='1.0'standalone='yes'?>",
            "<!-- metadata -->",
            "<?note inert?>",
            "\u{feff}\u{feff}",
            "<?xml version='1.0'?><?note?>",
            "<?xml version='1.0'?><?xml version='1.0'?>",
        ] {
            assert!(
                parse(format!("{prefix}{BASE}").as_bytes()).is_err(),
                "{prefix}"
            );
        }
    }

    #[test]
    fn refuse_bad_boundaries_and_partial_documents() {
        for xml in [
            "<Types>content</Types>",
            "<Types><Default></Types>",
            "<Types><Default><More/></Default></Types>",
            "<Types><Default Extension=\"a\" Extension=\"b\"/></Types>",
            "<Types/><Types/>",
            "<x:Types/>",
            "<Types><![CDATA[plain]]></Types>",
            "<a b='<'/>",
            "<a b='x\ny'/>",
            "<a b='\0'/>",
            "<a b='\u{fffe}'/>",
            "<a b='x'c='y'/>",
            "<a b=x/>",
            "<a b='x>",
            "<a/ >",
            "<a></a b='x'>",
        ] {
            assert!(parse(xml.as_bytes()).is_err(), "{xml}");
        }
        for i in 0..76 {
            let e = parse(&BASE.as_bytes()[..i]).unwrap_err();
            assert!(e.at <= i);
        }
    }

    #[test]
    fn specific_lexical_refusals() {
        for (xml, reason) in [
            ("<!DOCTYPE Types><Types/>", "xml-outside-profile:doctype"),
            ("<a Target='a&amp;b'/>", "xml-outside-profile:entity"),
            ("<a x='&#32;'/>", "xml-outside-profile:entity"),
            ("<a x='1' x='1'/>", "duplicate-attribute"),
            ("<a xml:base='a/'/>", "prefixed-attribute-not-allowed"),
            ("<a/> <extra/>", "xml-trailing-structure"),
        ] {
            assert_eq!(parse(xml.as_bytes()).unwrap_err().reason, reason);
        }
        assert_eq!(
            parse(b"<a>\x80").unwrap_err(),
            Fault {
                at: 3,
                reason: "xml-utf8"
            }
        );
    }

    #[test]
    fn lexical_only_no_semantic_interpretation() {
        let d = parse(b"<a xmlns='unknown'>\r\n <b Id='r' Type='urn:test' Target='meta/../core.xml' TargetMode='External'> </b> </a>").unwrap();
        let b = &d.children[0];
        assert!(b.closing.is_some());
        assert_eq!(b.attrs[2].value.text, "meta/../core.xml");
        assert_eq!(b.attrs[3].value.text, "External");
        assert!(parse(b"<Relationships/>").unwrap().children.is_empty());
    }

    #[test]
    fn bounds_and_order() {
        let mut bytes = BASE.as_bytes().to_vec();
        bytes.resize(PART, b' ');
        assert!(parse(&bytes).is_ok());
        bytes.push(0xff);
        assert_eq!(parse(&bytes).unwrap_err().reason, "part-input-byte-limit");
        assert_eq!(
            parse(b"<a b='' c='' d='' e='' f=''/>").unwrap_err().reason,
            "xml-attribute-limit"
        );
        let children = format!("<a>{}</a>", "<b/>".repeat(CHILDREN));
        assert!(parse(children.as_bytes()).is_ok());
        let excess = children.replace("</a>", "<b/></a>");
        assert_eq!(
            parse(excess.as_bytes()).unwrap_err().reason,
            "xml-child-limit"
        );
        let exact = format!("<a b='{}'/>", "x".repeat(TOKEN - "<a b=''/>".len()));
        assert!(parse(exact.as_bytes()).is_ok());
        assert_eq!(
            parse(exact.replace("/>", " />").as_bytes())
                .unwrap_err()
                .reason,
            "xml-token-limit"
        );
    }
}
