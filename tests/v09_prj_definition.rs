use ruat::exchange::prj_definition::{
    Definition, EntryKind, LexicalReference, MAX_ATTRIBUTES, MAX_BYTES, MAX_ELEMENTS, MemberKind,
    ReferenceRole, RefusalKind, inspect_definition,
};

const DECLARATION: &str = r#"<?xml version='1.0' encoding="utf-8" ?>"#;
const NAME: &str = r#"<Info Location="ProjectData"><Info Name="Synthetic Δ"/></Info>"#;

fn doc(body: &str) -> String {
    format!(r#"{DECLARATION}<project MetadataType="monolithic">{body}</project>"#)
}

fn named(body: &str) -> String {
    doc(&format!("{NAME}{body}"))
}

fn refuse(input: &[u8], kind: RefusalKind) -> usize {
    let problem = inspect_definition(input).expect_err("a refusal is required");
    assert_eq!(
        problem.kind, kind,
        "unexpected refusal offset {}",
        problem.offset
    );
    problem.offset
}

fn assert_name_offsets(d: &Definition<'_>, input: &str) {
    assert_eq!(&input[d.name.span.start..d.name.span.end], d.name.value);
}

#[test]
fn typed_census_of_synthetic_roles_and_literal_byte_spans() {
    let bytes = named(
        r#"
<Categories Location="Root">
 <Category><Info Name="color" DataType="string"/><Label><Info Name="green"/></Label></Category>
</Categories>
<WorkingFolders Location="Root"><Reference><Info Ref="session" Type="opaque"/></Reference></WorkingFolders>
<Files Location="Root">
 <File Location="source"><Info><Category UUID="u"><Label UUID="z"/></Category></Info>
 </File>
 <File Location="folder">
  <File Location="inner"><Info><Category UUID="v"><Label UUID="y"/></Category></Info>
  <LabelData><Info><Label UUID="flag" Value="opaque"/></Info></LabelData>
  </File>
  <DIR_SIGNIFIER><Info/></DIR_SIGNIFIER>
 </File>
</Files>
<EntryPoints Location="Root">
 <EntryPoint><Info File="opaque-action-one" Type="Basic"/></EntryPoint>
 <EntryPoint><Info Name="opaque-action-two" Type="Shutdown"><Extension Name="note" Value="opaque"/></Info></EntryPoint>
 <EntryPoint><Info Type="StartUp"/></EntryPoint>
</EntryPoints>
<ProjectPath Location="Root"><Reference><Info Ref="child/../data"/></Reference></ProjectPath>
<References Location="Root">
 <Reference Location="outside"><Info Ref="child/../../neighbor"/></Reference>
 <Reference Location="uncertain"><Info Ref="literal%marker"/></Reference>
</References>
"#,
    );
    let d = inspect_definition(bytes.as_bytes()).unwrap();
    assert_eq!(d.name.value, "Synthetic Δ");
    assert_name_offsets(&d, &bytes);
    assert_eq!(d.max_depth, 7);
    assert_eq!(
        d.members
            .iter()
            .map(|m| (m.kind, m.nested))
            .collect::<Vec<_>>(),
        [
            (MemberKind::NonDirectoryRecord, false),
            (MemberKind::MarkedDirectory, false),
            (MemberKind::NonDirectoryRecord, true),
        ]
    );
    assert!(bytes[d.members[1].span.start..d.members[1].span.end].contains("<DIR_SIGNIFIER>"));
    assert_eq!(
        d.entries.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [EntryKind::Basic, EntryKind::Shutdown, EntryKind::StartUp,]
    );
    assert_eq!(
        d.references
            .iter()
            .map(|r| (r.role, r.lexical))
            .collect::<Vec<_>>(),
        [
            (
                ReferenceRole::WorkingFolder,
                LexicalReference::RelativeWithoutEscape
            ),
            (
                ReferenceRole::ProjectPath,
                LexicalReference::RelativeWithoutEscape
            ),
            (
                ReferenceRole::ProjectReference,
                LexicalReference::RelativeEscapesRoot
            ),
            (
                ReferenceRole::ProjectReference,
                LexicalReference::Unclassified
            ),
        ]
    );
    let escaped = d.references[2].value_span;
    assert_eq!(&bytes[escaped.start..escaped.end], "child/../../neighbor");
    let debug = format!("{d:?}");
    assert!(
        !debug.contains("opaque-action")
            && !debug.contains("neighbor")
            && !debug.contains("literal%")
    );
}

#[test]
fn declaration_is_semantic_and_name_not_donor_specific() {
    let input = "\u{feff}<?xml\tversion = \"1.0\"\r\n encoding = 'UTF-8'?>\n\
<project MetadataType='monolithic'><Info Location='ProjectData'><Info Name='Other'/></Info></project>";
    let d = inspect_definition(input.as_bytes()).unwrap();
    assert_eq!(d.name.value, "Other");
    assert_name_offsets(&d, input);
    assert_eq!((d.elements, d.max_depth), (3, 3));
    assert!(d.members.is_empty() && d.entries.is_empty() && d.references.is_empty());
    for prefix in [
        "<?xml version='1.1' encoding='UTF-8'?>",
        "<?xml version='1.0' encoding='Latin1'?>",
        "<?xml version='1.0' encoding='UTF-8' standalone='no'?>",
        "<?xml encoding='UTF-8' version='1.0'?>",
    ] {
        let input = format!("{prefix}<project MetadataType='monolithic'>{NAME}</project>");
        refuse(input.as_bytes(), RefusalKind::Declaration);
    }
    refuse(
        format!("<project MetadataType='monolithic'>{NAME}</project>").as_bytes(),
        RefusalKind::Declaration,
    );
}

#[test]
fn unknown_layout_and_similar_wrong_ancestors_do_not_contribute() {
    for (body, kind) in [
        ("<Unknown/>", RefusalKind::UnknownElement),
        (
            r#"<Files Location="Root"><Info Name="Decoy"/></Files>"#,
            RefusalKind::UnknownElement,
        ),
        (
            r#"<Files Location="Root"><File><LabelData><Info><Label UUID="decoy" Value="opaque"/></Info></LabelData></File></Files>"#,
            RefusalKind::UnknownElement,
        ),
        (
            r#"<EntryPoints Location="Root"><Info Type="Basic"/></EntryPoints>"#,
            RefusalKind::UnknownElement,
        ),
        (
            r#"<References Location="Root"><Reference><Info Ref="out" Surprise="u"/></Reference></References>"#,
            RefusalKind::UnknownAttribute,
        ),
        (
            r#"<EntryPoints Location="Root"><EntryPoint><Info Type="startup"/></EntryPoint></EntryPoints>"#,
            RefusalKind::UnknownRoleValue,
        ),
        (
            r#"<ProjectPath Location="Elsewhere"/>"#,
            RefusalKind::UnknownRoleValue,
        ),
        (
            r#"<Files Location="Root"><File><File/></File></Files>"#,
            RefusalKind::MissingRole,
        ),
        (
            r#"<EntryPoints Location="Root"><EntryPoint/></EntryPoints>"#,
            RefusalKind::MissingRole,
        ),
        (
            r#"<References Location="Root"><Reference><Info Type="opaque"/></Reference></References>"#,
            RefusalKind::MissingRole,
        ),
    ] {
        refuse(named(body).as_bytes(), kind);
    }
    refuse(
        doc("<Info Location='NotProjectData'><Info Name='Decoy'/></Info>").as_bytes(),
        RefusalKind::UnknownRoleValue,
    );
    refuse(doc("").as_bytes(), RefusalKind::MissingRole);
    refuse(
        format!(r#"{DECLARATION}<MATLABProject xmlns="urn:marker"/>"#).as_bytes(),
        RefusalKind::Namespace,
    );
}

#[test]
fn duplicates_and_counted_records_fail_closed_before_a_result() {
    let dups = [
        (
            r#"<Files Location="Root"><File Location="same"/><File Location="same"/></Files>"#,
            RefusalKind::DuplicateIdentity,
        ),
        (
            r#"<EntryPoints Location="Root"><EntryPoint><Info Type="Basic"/><Info Type="Basic"/></EntryPoint></EntryPoints>"#,
            RefusalKind::DuplicateRole,
        ),
        (
            r#"<Files Location="Root" Location="Root"/>"#,
            RefusalKind::DuplicateAttribute,
        ),
        (
            r#"<References Location="Root"/><References Location="Root"/>"#,
            RefusalKind::DuplicateRole,
        ),
        (NAME, RefusalKind::DuplicateRole),
    ];
    for (body, why) in dups {
        refuse(named(body).as_bytes(), why);
    }
    let input = named(r#"<Files Location="Root" Count="9000"><File/></Files>"#);
    refuse(input.as_bytes(), RefusalKind::UnknownAttribute);
    let distinct = named(
        r#"<EntryPoints Location="Root"><EntryPoint><Info Type="Basic"/></EntryPoint><EntryPoint><Info Type="Basic"/></EntryPoint></EntryPoints>"#,
    );
    assert_eq!(
        inspect_definition(distinct.as_bytes())
            .unwrap()
            .entries
            .len(),
        2
    );
}

#[test]
fn no_markup_expansion_and_well_framed_consumption() {
    for body in [
        "<!DOCTYPE project>",
        "<!--opaque-->",
        "<![CDATA[ignored]]>",
        "<?inert value?>",
        "<Files Location='R&amp;oot'/>",
        "&marker;",
    ] {
        refuse(named(body).as_bytes(), RefusalKind::ForbiddenMarkup);
    }
    for body in [
        "<ns:Files/>",
        "<Files xmlns='urn:local'/>",
        "<Files xmlns:n='urn:local'/>",
    ] {
        refuse(named(body).as_bytes(), RefusalKind::Namespace);
    }
    for body in [
        "<Files Location='Root'></References>",
        "<Files Location='Root'/ >",
        "<Files Location='Root'X='bad'/>",
    ] {
        refuse(named(body).as_bytes(), RefusalKind::Syntax);
    }
    refuse(
        named("meaningful text").as_bytes(),
        RefusalKind::UnexpectedText,
    );
    refuse(
        format!("{}<extra/>", named("")).as_bytes(),
        RefusalKind::Syntax,
    );
    refuse(
        format!("{}<?inert?>", named("")).as_bytes(),
        RefusalKind::ForbiddenMarkup,
    );
    let mut invalid = named("").into_bytes();
    invalid.push(0xff);
    assert_eq!(refuse(&invalid, RefusalKind::Encoding), invalid.len() - 1);
    invalid.pop();
    invalid.extend_from_slice("\u{ffff}".as_bytes());
    refuse(&invalid, RefusalKind::Encoding);
}

#[test]
fn resource_caps_are_independent_of_business_records() {
    let plain = named("");
    let exact = format!("{plain}{}", " ".repeat(MAX_BYTES - plain.len()));
    assert_eq!(inspect_definition(exact.as_bytes()).unwrap().elements, 3);
    assert_eq!(
        refuse(format!("{exact} ").as_bytes(), RefusalKind::InputLimit),
        MAX_BYTES
    );
    let prefix = named(&format!(
        "<Categories Location='Root'>{}</Categories>",
        "<Category/>".repeat(MAX_ELEMENTS - 4)
    ));
    assert_eq!(
        inspect_definition(prefix.as_bytes()).unwrap().elements,
        MAX_ELEMENTS
    );
    let over = named(&format!(
        "<Categories Location='Root'>{}</Categories>",
        "<Category/>".repeat(MAX_ELEMENTS - 3)
    ));
    refuse(over.as_bytes(), RefusalKind::ElementLimit);
    let attrs = (0..MAX_ATTRIBUTES)
        .map(|n| format!(" a{n}='v'"))
        .collect::<String>();
    refuse(
        named(&format!("<Files{attrs}/>")).as_bytes(),
        RefusalKind::UnknownAttribute,
    );
    refuse(
        named(&format!("<Files{attrs} over='v'/>")).as_bytes(),
        RefusalKind::AttributeLimit,
    );
    // This unsupported ancestor reaches the closed vocabulary guard first.
    refuse(
        named(&format!(
            "{}{}",
            "<Files Location='Root'>".repeat(14),
            "</Files>".repeat(14)
        ))
        .as_bytes(),
        RefusalKind::UnknownElement,
    );
}

#[test]
fn reference_classification_never_authorizes_resolution() {
    let body = r#"<References Location="Root">
     <Reference><Info Ref="..\outside"/></Reference>
     <Reference><Info Ref="X:/rooted"/></Reference>
     <Reference><Info Ref="archive:opaque"/></Reference>
     <Reference><Info Ref="literal/descendant"/></Reference>
     <Reference><Info Ref=" literal with leading blank"/></Reference>
    </References>"#;
    let input = named(body);
    let d = inspect_definition(input.as_bytes()).unwrap();
    assert_eq!(
        d.references.iter().map(|r| r.lexical).collect::<Vec<_>>(),
        [
            LexicalReference::RelativeEscapesRoot,
            LexicalReference::RootedOrExternal,
            LexicalReference::RootedOrExternal,
            LexicalReference::RelativeWithoutEscape,
            LexicalReference::Unclassified,
        ]
    );
    assert!(
        d.references
            .iter()
            .all(|r| r.role == ReferenceRole::ProjectReference)
    );
    assert!(!format!("{d:?}").contains("X:/rooted"));
}
