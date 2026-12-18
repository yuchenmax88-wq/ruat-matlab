//! One explicit, bounded file adapter for the previously checked PRJ byte parser.
use ruat::exchange::prj_definition::{
    Definition, EntryKind, LexicalReference, MAX_BYTES, MemberKind, ReferenceRole, RefusalKind,
    inspect_definition,
};
use ruat::report::quote;
use std::{
    ffi::OsString,
    fs::{File, symlink_metadata},
    io::Read,
    path::Path,
};

struct Failure {
    code: &'static str,
    byte_offset: Option<usize>,
}

impl Failure {
    fn new(code: &'static str) -> Self {
        Self {
            code,
            byte_offset: None,
        }
    }

    fn from_parser(kind: RefusalKind, offset: usize) -> Self {
        use RefusalKind::*;
        let code = match kind {
            InputLimit => "P_PRJ_INPUT_LIMIT",
            DepthLimit => "P_PRJ_DEPTH_LIMIT",
            ElementLimit => "P_PRJ_ELEMENT_LIMIT",
            AttributeLimit => "P_PRJ_ATTRIBUTE_LIMIT",
            Encoding => "P_PRJ_ENCODING",
            Declaration => "P_PRJ_DECLARATION",
            ForbiddenMarkup => "P_PRJ_FORBIDDEN_MARKUP",
            Namespace => "P_PRJ_NAMESPACE",
            Syntax => "P_PRJ_SYNTAX",
            UnexpectedText => "P_PRJ_UNEXPECTED_TEXT",
            NotMonolithicDefinition => "P_PRJ_NOT_MONOLITHIC",
            UnknownElement => "P_PRJ_UNKNOWN_ELEMENT",
            UnknownAttribute => "P_PRJ_UNKNOWN_ATTRIBUTE",
            DuplicateAttribute => "P_PRJ_DUPLICATE_ATTRIBUTE",
            DuplicateRole => "P_PRJ_DUPLICATE_ROLE",
            DuplicateIdentity => "P_PRJ_DUPLICATE_IDENTITY",
            MissingRole => "P_PRJ_MISSING_ROLE",
            UnknownRoleValue => "P_PRJ_UNKNOWN_ROLE_VALUE",
        };
        Self {
            code,
            byte_offset: Some(offset),
        }
    }

    fn json(&self) -> String {
        let offset = self
            .byte_offset
            .map_or_else(|| "null".into(), |at| at.to_string());
        // Preserve the CLI's standard error envelope and add an operation-local
        // typed diagnostic. No path, untrusted source values, or OS error text.
        format!(
            r#"{{"schema":1,"status":"error","message":{0},"diagnostic":{{"code":{0},"byte_offset":{offset}}}}}"#,
            quote(self.code)
        )
    }
}

fn read_explicit(path: &Path) -> Result<Vec<u8>, Failure> {
    let io = |_| Failure::new("P_PRJ_SOURCE_IO");
    let kind = || Failure::new("P_PRJ_SOURCE_KIND");
    let limit = || Failure {
        code: "P_PRJ_INPUT_LIMIT",
        byte_offset: Some(MAX_BYTES),
    };
    // The explicitly named file is the *only* source. The ordinary trusted
    // filesystem is not a secure traversal boundary against concurrent swaps.
    let named = symlink_metadata(path).map_err(io)?;
    if !named.is_file() {
        return Err(kind());
    }
    if named.len() > MAX_BYTES as u64 {
        return Err(limit());
    }
    let file = File::open(path).map_err(io)?;
    let opened = file.metadata().map_err(io)?;
    if !opened.is_file() {
        return Err(kind());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (named.dev(), named.ino()) != (opened.dev(), opened.ino()) {
            return Err(kind());
        }
    }
    if opened.len() > MAX_BYTES as u64 {
        return Err(limit());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() > MAX_BYTES {
        return Err(limit());
    }
    Ok(bytes)
}

fn success(def: &Definition<'_>, bytes: usize) -> String {
    let mut dirs = 0;
    let mut nested = 0;
    for m in &def.members {
        dirs += (m.kind == MemberKind::MarkedDirectory) as usize;
        nested += m.nested as usize;
    }

    let mut entries = [0_usize; 3];
    for e in &def.entries {
        entries[match e.kind {
            EntryKind::Basic => 0,
            EntryKind::StartUp => 1,
            EntryKind::Shutdown => 2,
        }] += 1;
    }
    let mut references = [0_usize; 3];
    let mut lexical = [0_usize; 3];
    for r in &def.references {
        references[match r.role {
            ReferenceRole::ProjectPath => 0,
            ReferenceRole::ProjectReference => 1,
            ReferenceRole::WorkingFolder => 2,
        }] += 1;
        lexical[match r.lexical {
            LexicalReference::RelativeWithoutEscape => 0,
            LexicalReference::RelativeEscapesRoot | LexicalReference::RootedOrExternal => 1,
            LexicalReference::Unclassified => 2,
        }] += 1;
    }
    format!(
        concat!(
            r#"{{"schema":"ruat-prj-definition-inspect/1","operation":"inspect","status":"inspect_only","#,
            r#""profile":"observed-monolithic-xml","bytes":{},"elements":{},"max_depth":{},"#,
            r#""project_name_present":true,"project_name_span":[{},{}],"#,
            r#""members":{{"declarations":{},"marked_directories":{},"nested":{}}},"#,
            r#""entries":{{"basic":{},"startup":{},"shutdown":{}}},"#,
            r#""references":{{"project_paths":{},"project_references":{},"working_folders":{},"#,
            r#""lexical_no_parent_escape":{},"lexical_outside_root_or_external_looking":{},"unclassified":{}}},"#,
            r#""member_existence_checked":false,"references_followed":false,"#,
            r#""executed":false,"wrote_output":false}}"#
        ),
        bytes,
        def.elements,
        def.max_depth,
        def.name.span.start,
        def.name.span.end,
        def.members.len(),
        dirs,
        nested,
        entries[0],
        entries[1],
        entries[2],
        references[0],
        references[1],
        references[2],
        lexical[0],
        lexical[1],
        lexical[2],
    )
}

fn run(args: &[OsString]) -> Result<String, Failure> {
    let [word] = args else {
        return Err(Failure::new("P_PRJ_USAGE"));
    };
    let path = Path::new(word);
    if path.extension().is_none_or(|ext| ext != "xml") {
        return Err(Failure::new("P_PRJ_USAGE"));
    }
    let source = read_explicit(path)?;
    let def = inspect_definition(&source).map_err(|r| Failure::from_parser(r.kind, r.offset))?;
    Ok(success(&def, source.len()))
}

pub(crate) fn execute(args: &[OsString]) -> u8 {
    match run(args) {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(problem) => {
            println!("{}", problem.json());
            2
        }
    }
}
