//! Fixed owned profile: model-affecting auxiliaries are validated, not opened or restored.
use std::collections::BTreeMap;

#[path = "profile_digest.rs"]
mod profile_digest;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Reject<'a> {
    pub(super) part: &'a str,
    pub(super) reason: &'static str,
}
type Result<'a, T> = std::result::Result<T, Reject<'a>>;
#[derive(Clone, Debug, Eq, PartialEq)]
enum Event<'a> {
    Open(&'a str, BTreeMap<&'a str, &'a str>),
    Empty(&'a str, BTreeMap<&'a str, &'a str>),
    Close(&'a str),
    Text(&'a str),
}
const LOW: &str = r#"<?xml version="1.0" encoding="utf-8"?>"#;
const HIGH: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
const COMMENT: &str = "<!-- Version information for MathWorks R2024b Release -->";
const MAX_BYTES: usize = 16_384;
const MAX_EVENTS: usize = 128;
const MAX_DEPTH: usize = 12;
fn name(s: &str) -> Option<(&str, &str)> {
    let e = s
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(b))
        .count();
    if e == 0 || e > 64 || !s.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    Some((&s[..e], &s[e..]))
}
fn scan<'a>(raw: &'a [u8], prolog: &str, comment: Option<&str>) -> Option<Vec<Event<'a>>> {
    scan_bounded(raw, prolog, comment, MAX_BYTES, MAX_EVENTS)
}
fn scan_bounded<'a>(
    raw: &'a [u8],
    prolog: &str,
    comment: Option<&str>,
    byte_cap: usize,
    event_cap: usize,
) -> Option<Vec<Event<'a>>> {
    if raw.len() > byte_cap
        || raw
            .iter()
            .any(|b| !matches!(*b, b' '..=b'~' | b'\n' | b'\t'))
    {
        return None;
    }
    let mut s = std::str::from_utf8(raw)
        .ok()?
        .strip_prefix(prolog)?
        .trim_ascii_start();
    if let Some(known) = comment {
        s = s.strip_prefix(known)?.trim_ascii_start();
    }
    let mut roots = 0;
    let mut stack = Vec::new();
    let mut out = Vec::new();
    while !s.is_empty() {
        s = s.trim_ascii_start();
        if s.is_empty() {
            break;
        }
        if out.len() >= event_cap {
            return None;
        }
        if let Some(rest) = s.strip_prefix("</") {
            let (n, tail) = name(rest)?;
            if stack.pop() != Some(n) {
                return None;
            }
            out.push(Event::Close(n));
            s = tail.trim_ascii_start().strip_prefix('>')?;
        } else if let Some(rest) = s.strip_prefix('<') {
            let (n, mut tail) = name(rest)?;
            let mut attrs = BTreeMap::new();
            let empty = loop {
                let blank = tail.trim_ascii_start();
                if let Some(r) = blank.strip_prefix("/>") {
                    tail = r;
                    break true;
                }
                if let Some(r) = blank.strip_prefix('>') {
                    tail = r;
                    break false;
                }
                if blank.len() == tail.len() || attrs.len() == 16 {
                    return None;
                }
                let (k, r) = name(blank)?;
                let text = r
                    .trim_ascii_start()
                    .strip_prefix('=')?
                    .trim_ascii_start()
                    .strip_prefix('"')?;
                let (value, r) = text.split_once('"')?;
                if value.len() > 256
                    || value
                        .bytes()
                        .any(|b| matches!(b, b'&' | b'<' | b'>' | b'\n' | b'\t'))
                    || attrs.insert(k, value).is_some()
                {
                    return None;
                }
                tail = r;
            };
            if stack.is_empty() {
                roots += 1;
                if roots != 1 {
                    return None;
                }
            }
            if empty {
                out.push(Event::Empty(n, attrs));
            } else {
                if stack.len() >= MAX_DEPTH {
                    return None;
                }
                stack.push(n);
                out.push(Event::Open(n, attrs));
            }
            s = tail;
        } else {
            if stack.is_empty() {
                return None;
            }
            let i = s.find('<')?;
            let value = s[..i].trim_ascii_end();
            if value.is_empty()
                || value.len() > 1024
                || (value.contains('&')
                    && !matches!(
                        value,
                        "%&lt;Auto&gt;"
                            | "%&lt;AutoIncrement:1.1&gt;"
                            | "Intel-&gt;x86-64 (Windows64)"
                    ))
            {
                return None;
            }
            out.push(Event::Text(value));
            s = &s[i..];
        }
    }
    (roots == 1 && stack.is_empty()).then_some(out)
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || matches!(b, b'a'..=b'f')
            }
        })
        && s.bytes().any(|b| b.is_ascii_hexdigit() && b != b'0')
}
// A literal template role must be matched first; only its declared UUID attribute is
// substituted after checking spelling and retaining repeats for a back-reference check.
fn tags_equal(a: &Event<'_>, b: &Event<'_>, ids: &mut BTreeMap<&'static str, String>) -> bool {
    let (an, aa, bn, bb) = match (a, b) {
        (Event::Open(an, aa), Event::Open(bn, bb))
        | (Event::Empty(an, aa), Event::Empty(bn, bb)) => (*an, aa, *bn, bb),
        _ => return a == b,
    };
    if an != bn || aa.len() != bb.len() {
        return false;
    }
    for (k, t) in bb {
        let Some(actual) = aa.get(k) else {
            return false;
        };
        let slot = match (*k, *t) {
            ("uuid", "$a") => Some("a"),
            ("uuid", "$b") => Some("b"),
            ("uuid", "$c") => Some("c"),
            ("uuid", "$d") => Some("d"),
            ("uuid", "$e") => Some("e"),
            ("uuid", "$f") => Some("f"),
            _ => None,
        };
        if let Some(k) = slot {
            if !uuid(actual) {
                return false;
            }
            if let Some(value) = ids.get(k) {
                if value != actual {
                    return false;
                }
            } else {
                if ids.values().any(|v| v == actual) {
                    return false;
                }
                ids.insert(k, (*actual).into());
            }
        } else if actual != t {
            return false;
        }
    }
    true
}
fn check<'a>(
    part: &'a str,
    raw: &[u8],
    expected: &str,
    prolog: &str,
    comment: Option<&str>,
) -> Result<'a, ()> {
    let got = scan(raw, prolog, comment).ok_or(Reject {
        part,
        reason: "closed-xml-syntax",
    })?;
    let expected = scan(expected.as_bytes(), prolog, comment).ok_or(Reject {
        part,
        reason: "profile-template",
    })?;
    let mut ids = BTreeMap::new();
    if got.len() != expected.len()
        || !got
            .iter()
            .zip(&expected)
            .all(|(a, b)| tags_equal(a, b, &mut ids))
    {
        return Err(Reject {
            part,
            reason: "unexpected-model-affecting-record",
        });
    }
    Ok(())
}

pub(super) fn defaults(raw: &[u8]) -> Result<'static, ()> {
    check(
        "simulink/bddefaults.xml",
        raw,
        concat!(
            r#"<?xml version="1.0" encoding="utf-8"?>"#,
            r#"<BlockDiagramDefaults><MaskDefaults SelfModifiable="off">
<Display IconFrame="on" IconOpaque="opaque" RunInitForIconRedraw="analyze" IconRotate="none" PortRotate="default" IconUnits="autoscale"/>
<MaskParameter Evaluate="on" Tunable="on" NeverSave="off" Internal="off" ReadOnly="off" Enabled="on" Visible="on" ToolTip="on"/>
<DialogControl><ControlOptions Visible="on" Enabled="on" Row="new" HorizontalStretch="on" PromptLocation="top" Orientation="horizontal" Scale="linear" TextType="Plain Text" Expand="off" ShowFilter="on" ShowParameterName="on" WordWrap="on" AlignPrompts="off"/></DialogControl>
</MaskDefaults></BlockDiagramDefaults>"#
        ),
        LOW,
        None,
    )
}
pub(super) fn dictionary(raw: &[u8]) -> Result<'static, ()> {
    check(
        "simulink/modelDictionary.xml",
        raw,
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<MF0 version="1.1" defaultPackage="slid" packageUris="http://schema.mathworks.com/mf0/slid/R2023a_20220628"><System type="System" uuid="$a"><Interface type="Interface" uuid="$b"/></System></MF0>"#
        ),
        HIGH,
        None,
    )
}
pub(super) fn schedule(raw: &[u8]) -> Result<'static, ()> {
    check(
        "simulink/ScheduleCore.xml",
        raw,
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<sltp_graph version="1.1" packageUris="http://schema.mathworks.com/mf0/sltp_mm/R2024b_202402211119">
<sltp.mm.core.Context type="sltp.mm.core.Context" uuid="$a">
<defaultEventBehavior type="sltp.mm.core.EventBehavior" uuid="$b"/>
<editorState type="sltp.mm.core.EditorState" uuid="$c"><panelState type="sltp.mm.core.EditorPanelState" uuid="$d"/></editorState>
<rootTask type="sltp.mm.core.Task" uuid="$e"><context type="sltp.mm.core.Context" uuid="$a"/><explicit>false</explicit><name>Default</name><priority>-2147483648</priority><subgraph type="sltp.mm.core.Graph" uuid="$f"/></rootTask>
</sltp.mm.core.Context></sltp_graph>"#
        ),
        HIGH,
        None,
    )
}
pub(super) fn config_info(raw: &[u8]) -> Result<'static, ()> {
    check(
        "simulink/configSetInfo.xml",
        raw,
        concat!(
            r#"<?xml version="1.0" encoding="utf-8"?>"#,
            r#"<ConfigSetInfo><ConfigSet PartName="/simulink/configSet0.xml" Active="true">Configuration</ConfigSet></ConfigSetInfo>"#
        ),
        LOW,
        None,
    )
}
pub(super) fn release(raw: &[u8]) -> Result<'static, ()> {
    check(
        "metadata/mwcorePropertiesReleaseInfo.xml",
        raw,
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            "<!-- Version information for MathWorks R2024b Release -->",
            "<MathWorks_version_info><version>24.2.0.2712019</version><release>R2024b</release><description></description><date>Aug 22 2024</date><checksum>75238527</checksum></MathWorks_version_info>"
        ),
        HIGH,
        Some(COMMENT),
    )
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct ScalarSystem {
    pub(super) constant: i32,
    pub(super) gain: i32,
    pub(super) rectangles: [[i32; 4]; 3],
}
fn scalar(s: &str) -> Option<i32> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.is_empty()
        || digits.len() > 7
        || !digits.bytes().all(|b| b.is_ascii_digit())
        || (digits.starts_with('0') && (digits.len() > 1 || s.starts_with('-')))
    {
        return None;
    }
    s.parse()
        .ok()
        .filter(|n| (-1_000_000..=1_000_000).contains(n))
}
fn rect(s: &str) -> Option<[i32; 4]> {
    let mut parts = s.strip_prefix('[')?.strip_suffix(']')?.split(',');
    let mut values = [0; 4];
    for value in &mut values {
        *value = scalar(parts.next()?.trim_ascii())?;
    }
    (parts.next().is_none() && values[0] < values[2] && values[1] < values[3]).then_some(values)
}
const SYSTEM_PART: &str = "simulink/systems/system_root.xml";
const SCALAR_TEMPLATE: &str = concat!(
    r#"<?xml version="1.0" encoding="utf-8"?>"#,
    r#"
<System>
 <P Name="Location">[0, 0, 0, 0]</P><P Name="ReportName">simulink-default.rpt</P><P Name="SIDHighWatermark">3</P>
 <Block BlockType="Constant" Name="C" SID="1"><P Name="Position">$posC</P><P Name="ZOrder">1</P><P Name="Value">$constant</P><P Name="OutDataTypeStr">double</P><P Name="SampleTime">1</P></Block>
 <Block BlockType="Gain" Name="G" SID="2"><P Name="Position">$posG</P><P Name="ZOrder">2</P><P Name="Gain">$gain</P><P Name="OutDataTypeStr">double</P><P Name="SampleTime">1</P></Block>
 <Block BlockType="Outport" Name="Out1" SID="3"><P Name="Position">$posO</P><P Name="ZOrder">3</P><P Name="OutDataTypeStr">double</P><P Name="PortDimensions">1</P><P Name="VarSizeSig">No</P><P Name="SampleTime">1</P><P Name="SignalType">real</P></Block>
 <Line><P Name="ZOrder">1</P><P Name="Src">1#out:1</P><P Name="Dst">2#in:1</P></Line>
 <Line><P Name="ZOrder">2</P><P Name="Src">2#out:1</P><P Name="Dst">3#in:1</P></Line>
</System>
"#
);

pub(super) fn scalar_system(raw: &[u8]) -> Result<'static, ScalarSystem> {
    const P: &str = SYSTEM_PART;
    const T: &str = SCALAR_TEMPLATE;
    let got = scan(raw, LOW, None).ok_or(Reject {
        part: P,
        reason: "closed-system-xml",
    })?;
    let want = scan(T.as_bytes(), LOW, None).ok_or(Reject {
        part: P,
        reason: "profile-template",
    })?;
    let mismatch = Reject {
        part: P,
        reason: "unexpected-model-affecting-record",
    };
    if got.len() != want.len() {
        return Err(mismatch);
    }
    let mut coords = [None; 3];
    let mut constant = None;
    let mut gain = None;
    for (g, w) in got.iter().zip(want.iter()) {
        match (g, w) {
            (Event::Text(x), Event::Text("$posC")) => coords[0] = rect(x),
            (Event::Text(x), Event::Text("$posG")) => coords[1] = rect(x),
            (Event::Text(x), Event::Text("$posO")) => coords[2] = rect(x),
            (Event::Text(x), Event::Text("$constant")) => constant = scalar(x),
            (Event::Text(x), Event::Text("$gain")) => gain = scalar(x),
            _ if g == w => (),
            _ => return Err(mismatch),
        }
    }
    let numeric = Reject {
        part: P,
        reason: "invalid-typed-literal",
    };
    let [Some(c), Some(g), Some(o)] = coords else {
        return Err(numeric);
    };
    match (constant, gain) {
        (Some(constant), Some(gain)) => Ok(ScalarSystem {
            constant,
            gain,
            rectangles: [c, g, o],
        }),
        _ => Err(numeric),
    }
}

pub(super) fn diagram(raw: &[u8]) -> Result<'static, ()> {
    const PART: &str = "simulink/blockdiagram.xml";
    const T: &str = concat!(
        r#"<?xml version="1.0" encoding="utf-8"?>"#,
        r#"
<ModelInformation Version="1.0">
  <Model>
    <P Name="ModelUUID">$uuid</P>
    <P Name="SLXCompressionType">None</P>
    <P Name="LastSavedArchitecture">glnxa64</P>
    <ConfigManagerSettings>
      <P Name="ModifiedByFormat">%&lt;Auto&gt;</P>
      <P Name="ModifiedDateFormat">%&lt;Auto&gt;</P>
      <P Name="ModelVersionFormat">%&lt;AutoIncrement:1.1&gt;</P>
    </ConfigManagerSettings>
    <SimulationSettings>
      <P Name="SimulationMode">normal</P>
      <Object PropName="DataLoggingOverride" ObjectID="1" ClassName="Simulink.SimulationData.ModelLoggingInfo">
        <P Name="model_" Class="char">$bdroot</P>
        <P Name="overrideMode_" Class="uint32">0U</P>
        <Array PropName="logAsSpecifiedByModels_" Type="Cell" Dimension="1*1"><Cell Class="char">$bdroot</Cell></Array>
        <Array PropName="logAsSpecifiedByModelsSSIDs_" Type="Cell" Dimension="1*1"><Cell Class="double">[]</Cell></Array>
      </Object>
    </SimulationSettings>
    <EngineSettings><P Name="ConfigurableSubsystemUsage">warning</P></EngineSettings>
    <ConcurrentExecutionSettings>
      <Object PropName="DataTransfer" ObjectID="2" ClassName="Simulink.GlobalDataTransfer">
        <P Name="DefaultTransitionBetweenSyncTasks" Class="char">Ensure deterministic transfer (maximum delay)</P>
        <P Name="DefaultTransitionBetweenAsyncTasks" Class="char">Ensure data integrity only</P>
        <P Name="DefaultTransitionBetweenContTasks" Class="char">Ensure deterministic transfer (minimum delay)</P>
        <P Name="DefaultExtrapolationMethodBetweenContTasks" Class="char">None</P>
      </Object>
    </ConcurrentExecutionSettings>
    <System Ref="system_root"/>
  </Model>
</ModelInformation>
"#
    );
    let got = scan(raw, LOW, None).ok_or(Reject {
        part: PART,
        reason: "closed-diagram-xml",
    })?;
    let want = scan(T.as_bytes(), LOW, None).ok_or(Reject {
        part: PART,
        reason: "profile-template",
    })?;
    if got.len() != want.len()
        || !got.iter().zip(&want).all(|(a, b)| match (a, b) {
            (Event::Text(s), Event::Text("$uuid")) => uuid(s),
            _ => a == b,
        })
    {
        return Err(Reject {
            part: PART,
            reason: "unexpected-diagram-record",
        });
    }
    Ok(())
}

pub(super) fn interface(raw: &[u8]) -> Result<'static, ()> {
    const PART: &str = "simulink/graphicalInterface.json";
    const WANT:&[u8]=br#"{"GraphicalInterface":{"PreCompExecutionDomainType":"Unset","RootOutports":[{"ComplexityExpr":"0","DataTypeExpr":"double","DimensionsExpr":"[1]","Name":"Out1"}],"SimulinkSubDomainType":"Simulink","SolverName":"FixedStepDiscrete"}}"#;
    let denied = Reject {
        part: PART,
        reason: "unexpected-interface-record",
    };
    if raw.len() > 4096 {
        return Err(denied);
    }
    let mut canonical = Vec::new();
    let mut quoted = false;
    for &b in raw {
        if b == b'"' {
            quoted = !quoted;
            canonical.push(b);
        } else if !quoted && matches!(b, b' ' | b'\n' | b'\r' | b'\t') {
        } else if matches!(b, b' '..=b'~') && b != b'\\' {
            canonical.push(b);
        } else {
            return Err(denied);
        }
    }
    if quoted || canonical != WANT {
        return Err(denied);
    }
    Ok(())
}

fn owner_prop<'a>(events: &'a [Event<'a>], class: &str, field: &str) -> Option<&'a str> {
    let owners: Vec<_> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Event::Open("Object", attrs) if attrs.get("ClassName") == Some(&class) => Some(i),
            _ => None,
        })
        .collect();
    let &[start] = owners.as_slice() else {
        return None;
    };
    let mut level = 0usize;
    let mut result = None;
    for (off, e) in events[start + 1..].iter().enumerate() {
        match e {
            Event::Close("Object") if level == 0 => break,
            Event::Open("P", attrs) if level == 0 && attrs.get("Name") == Some(&field) => {
                let text = match events.get(start + off + 2)? {
                    Event::Text(t) => *t,
                    _ => return None,
                };
                if result.replace(text).is_some() {
                    return None;
                }
                level += 1;
            }
            Event::Open(..) => level += 1,
            Event::Close(..) => {
                level = level.checked_sub(1)?;
            }
            _ => (),
        }
    }
    result
}

// Injective event encoding. Attribute order is the parser's BTreeMap order;
// tag form, element order and text are preserved, not XML whitespace.
fn config_fingerprint(events: &[Event<'_>]) -> [u8; 32] {
    fn part(out: &mut Vec<u8>, value: &str) {
        out.extend_from_slice(&(value.len() as u32).to_be_bytes());
        out.extend_from_slice(value.as_bytes());
    }
    let mut out = Vec::new();
    for event in events {
        match event {
            Event::Open(name, attrs) | Event::Empty(name, attrs) => {
                out.push(if matches!(event, Event::Open(..)) {
                    b'O'
                } else {
                    b'E'
                });
                part(&mut out, name);
                out.extend_from_slice(&(attrs.len() as u32).to_be_bytes());
                for (name, value) in attrs {
                    part(&mut out, name);
                    part(&mut out, value);
                }
            }
            Event::Close(name) => {
                out.push(b'C');
                part(&mut out, name);
            }
            Event::Text(text) => {
                out.push(b'T');
                part(&mut out, text);
            }
        }
    }
    profile_digest::sha256(&out)
}

/// A narrow authored fixture configuration profile. Source objects are not interpreted
/// or copied to RUAT; only checked source time/solver and observation settings justify
/// the stateless scalar projection. Everything else is an exact allowed event schema.
pub(super) fn config(raw: &[u8]) -> Result<'static, ()> {
    const PART: &str = "simulink/configSet0.xml";
    const EXPECTED: [u8; 32] = [
        0x1a, 0xf3, 0x6b, 0x9f, 0x76, 0x99, 0x30, 0x3a, 0x8d, 0x32, 0x5d, 0x7d, 0x1f, 0x9e, 0x2a,
        0x2d, 0xc3, 0xd8, 0xa6, 0xe4, 0x48, 0x83, 0x5b, 0x07, 0xd9, 0xa1, 0x1a, 0x1f, 0x16, 0xed,
        0x59, 0x02,
    ];
    let got = scan_bounded(raw, LOW, None, 65_536, 2_600).ok_or(Reject {
        part: PART,
        reason: "closed-config-xml",
    })?;
    const EMPTY: [&str; 28] = [
        "SimCustomSourceCode",
        "SimCustomHeaderCode",
        "SimCustomInitializer",
        "SimCustomTerminator",
        "SimUserSources",
        "SimUserIncludeDirs",
        "SimUserLibraries",
        "SimUserDefines",
        "SimCustomCompilerFlags",
        "SimCustomLinkerFlags",
        "EmbeddedCoderDictionary",
        "TLCOptions",
        "PostCodeGenCommand",
        "CustomSourceCode",
        "CustomHeaderCode",
        "CustomInclude",
        "CustomSource",
        "CustomLibrary",
        "CustomDefine",
        "CustomBLASCallback",
        "CustomLAPACKCallback",
        "CustomFFTCallback",
        "CustomInitializer",
        "CustomTerminator",
        "CustomCommentsFcn",
        "DefineNamingFcn",
        "ParamNamingFcn",
        "SignalNamingFcn",
    ];
    for key in EMPTY {
        if got.iter().filter(|e| matches!(e,Event::Empty("P",attrs) if attrs.len()==1 && attrs.get("Name")==Some(&key))).count()!=1
            || got.iter().any(|e| matches!(e,Event::Open("P",attrs) if attrs.get("Name")==Some(&key)))
        {return Err(Reject{part:PART,reason:"nonempty-or-missing-code-field"});}
    }
    for (class, field, expected) in [
        ("Simulink.SolverCC", "StartTime", "0"),
        ("Simulink.SolverCC", "StopTime", "3"),
        ("Simulink.SolverCC", "FixedStep", "1"),
        ("Simulink.SolverCC", "SolverName", "FixedStepDiscrete"),
        ("Simulink.DataIOCC", "LoadExternalInput", "off"),
        ("Simulink.DataIOCC", "LoadInitialState", "off"),
        ("Simulink.DataIOCC", "SaveFormat", "Array"),
        ("Simulink.DataIOCC", "SaveOutput", "on"),
        ("Simulink.DataIOCC", "SaveTime", "on"),
        ("Simulink.DataIOCC", "LoggingToFile", "off"),
        ("Simulink.DataIOCC", "SignalLogging", "off"),
    ] {
        if owner_prop(&got, class, field) != Some(expected) {
            return Err(Reject {
                part: PART,
                reason: "unsupported-effective-settings",
            });
        }
    }
    if config_fingerprint(&got) != EXPECTED {
        return Err(Reject {
            part: PART,
            reason: "unexpected-config-record",
        });
    }
    Ok(())
}

fn wire_port(raw: &str, output: bool) -> Option<super::DirectPort> {
    let (sid, tail) = raw.split_once('#')?;
    let (direction, port) = tail.split_once(':')?;
    if direction != if output { "out" } else { "in" } {
        return None;
    }
    let positive = |s: &str| u32::try_from(scalar(s)?).ok().filter(|n| *n > 0);
    let port = positive(port)?;
    (port <= 64).then_some(super::DirectPort {
        sid: positive(sid)?,
        port,
    })
}
fn display_id(s: &str, kind: bool) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || (kind && b == b'-'))
}
pub(super) fn inspect_system(raw: &[u8]) -> Result<'static, super::Inspection> {
    use super::{DirectWire, InspectNode, Inspection};
    let err = |reason| Reject {
        part: SYSTEM_PART,
        reason,
    };
    let got = scan(raw, LOW, None).ok_or_else(|| err("closed-system-xml"))?;
    let want =
        scan(SCALAR_TEMPLATE.as_bytes(), LOW, None).ok_or_else(|| err("profile-template"))?;
    let unexpected = || err("unexpected-model-affecting-record");
    if got.len() != want.len() {
        return Err(unexpected());
    }
    let mut nodes = Vec::with_capacity(3);
    let mut ports = [None; 4];
    for (g, w) in got.iter().zip(&want) {
        let mark = match w {
            Event::Text("1#out:1") => Some(0),
            Event::Text("2#in:1") => Some(1),
            Event::Text("2#out:1") => Some(2),
            Event::Text("3#in:1") => Some(3),
            _ => None,
        };
        if let Some(i) = mark {
            let Event::Text(actual) = g else {
                return Err(err("wire-structure"));
            };
            ports[i] =
                Some(wire_port(actual, i % 2 == 0).ok_or_else(|| err("wire-invalid-endpoint"))?);
            continue;
        }
        match (g, w) {
            (Event::Open("Block", a), Event::Open("Block", e)) => {
                let (Some(sid), Some(name), Some(kind)) = (
                    a.get("SID").copied(),
                    a.get("Name").copied(),
                    a.get("BlockType").copied(),
                ) else {
                    return Err(unexpected());
                };
                if a.len() != 3
                    || e.get("SID").copied() != Some(sid)
                    || (sid != "2" && a != e)
                    || !display_id(name, false)
                    || !display_id(kind, true)
                {
                    return Err(unexpected());
                }
                let sid = match sid {
                    "1" => 1,
                    "2" => 2,
                    "3" => 3,
                    _ => return Err(unexpected()),
                };
                if nodes.iter().any(|n: &InspectNode| n.name == name) {
                    return Err(err("duplicate-block-name"));
                }
                nodes.push(InspectNode {
                    sid,
                    name: name.into(),
                    kind: kind.into(),
                    kind_supported: e.get("BlockType").copied() == Some(kind),
                });
            }
            (Event::Text(x), Event::Text("$posC" | "$posG" | "$posO")) if rect(x).is_some() => (),
            (Event::Text(x), Event::Text("$constant" | "$gain")) if scalar(x).is_some() => (),
            _ if g == w => (),
            _ => return Err(unexpected()),
        }
    }
    let [Some(s1), Some(d1), Some(s2), Some(d2)] = ports else {
        return Err(err("wire-structure"));
    };
    let wires = [
        DirectWire { src: s1, dst: d1 },
        DirectWire { src: s2, dst: d2 },
    ];
    let nodes: [InspectNode; 3] = nodes.try_into().map_err(|_| unexpected())?;
    for w in &wires {
        for (endpoint, output) in [(w.src, true), (w.dst, false)] {
            let n = nodes
                .iter()
                .find(|n| n.sid == endpoint.sid)
                .ok_or_else(|| err("wire-dangling-endpoint"))?;
            if n.kind_supported
                && (endpoint.port != 1
                    || (output && n.kind == "Outport")
                    || (!output && n.kind == "Constant"))
            {
                return Err(err("wire-known-port-direction-or-index"));
            }
        }
    }
    if d1 == d2 {
        return Err(err("wire-duplicate-destination"));
    }
    Ok(Inspection { nodes, wires })
}
