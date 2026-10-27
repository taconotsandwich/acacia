use std::path::{Path, PathBuf};

const WIRE_TYPES: [&str; 5] = [
    "EditorHostError",
    "EditorHostErrorKind",
    "EditorHostRequest",
    "EditorHostResponse",
    "EditorHostValue",
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("protocol crate must live under the workspace crates directory")
        .to_path_buf()
}

fn rust_sources(root: &Path) -> Vec<(PathBuf, String)> {
    fn visit(root: &Path, sources: &mut Vec<(PathBuf, String)>) {
        for entry in std::fs::read_dir(root).expect("read Rust source directory") {
            let path = entry.expect("read Rust source entry").path();
            if path.is_dir() {
                visit(&path, sources);
            } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
                sources.push((
                    path.clone(),
                    std::fs::read_to_string(&path).expect("read Rust source"),
                ));
            }
        }
    }

    let mut sources = Vec::new();
    visit(root, &mut sources);
    sources
}

fn use_statements(source: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = None::<String>;

    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(statement) = current.as_mut() {
            statement.push_str(trimmed);
            if trimmed.contains(';') {
                statements.push(current.take().expect("use statement must exist"));
            }
            continue;
        }

        let starts_use = trimmed.starts_with("use ")
            || trimmed.starts_with("pub use ")
            || (trimmed.starts_with("pub(") && trimmed.contains(" use "));
        if starts_use {
            if trimmed.contains(';') {
                statements.push(trimmed.to_string());
            } else {
                current = Some(trimmed.to_string());
            }
        }
    }

    assert!(current.is_none(), "unterminated Rust use statement");
    statements
}

fn type_aliases(source: &str) -> Vec<String> {
    let mut aliases = Vec::new();
    let mut current = None::<String>;

    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(alias) = current.as_mut() {
            alias.push_str(trimmed);
            if trimmed.contains(';') {
                aliases.push(current.take().expect("type alias must exist"));
            }
            continue;
        }

        let starts_alias = trimmed.starts_with("type ")
            || trimmed.starts_with("pub type ")
            || (trimmed.starts_with("pub(") && trimmed.contains(" type "));
        if starts_alias {
            if trimmed.contains(';') {
                aliases.push(trimmed.to_string());
            } else {
                current = Some(trimmed.to_string());
            }
        }
    }

    assert!(current.is_none(), "unterminated Rust type alias");
    aliases
}

fn contains_wire_type(source: &str) -> bool {
    WIRE_TYPES
        .iter()
        .any(|wire_type| source.contains(wire_type))
}

#[test]
fn wire_types_have_one_canonical_definition() {
    let root = workspace_root();
    let canonical = root.join("crates/acacia-editor-protocol/src/lib.rs");
    let declarations = [
        ("EditorHostValue", "pub enum EditorHostValue {"),
        ("EditorHostRequest", "pub struct EditorHostRequest {"),
        ("EditorHostErrorKind", "pub enum EditorHostErrorKind {"),
        ("EditorHostError", "pub struct EditorHostError {"),
        ("EditorHostResponse", "pub struct EditorHostResponse {"),
    ];

    let mut sources = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).expect("read workspace crates") {
        let source_root = entry.expect("read workspace crate").path().join("src");
        if source_root.is_dir() {
            sources.extend(rust_sources(&source_root));
        }
    }

    for (wire_type, declaration) in declarations {
        let owners = sources
            .iter()
            .filter_map(|(path, source)| source.contains(declaration).then_some(path))
            .collect::<Vec<_>>();
        assert_eq!(
            owners,
            vec![&canonical],
            "{wire_type} must be defined only by acacia-editor-protocol"
        );
    }
}

#[test]
fn consumers_import_wire_types_from_the_protocol_crate() {
    let root = workspace_root();
    let crates_root = root.join("crates");
    let protocol_root = crates_root.join("acacia-editor-protocol");

    for (path, source) in rust_sources(&crates_root) {
        if path.starts_with(&protocol_root) {
            continue;
        }

        for statement in use_statements(&source) {
            let compact = statement
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect::<String>();
            let reexports_protocol = compact.starts_with("pubuseacacia_editor_protocol")
                || (compact.starts_with("pub(") && compact.contains(")useacacia_editor_protocol"));
            // Public authoring values are shared with the SDK; wire envelopes
            // remain available only through their canonical protocol owner.
            let public_data = (compact.starts_with("pubuseacacia_editor_protocol::build::{")
                || compact == "pubuseacacia_editor_protocol::viewport::SnapSettings;"
                || compact == "pubuseacacia_editor_protocol::viewport::ToolPointerButton;")
                && !compact.contains('*')
                && !contains_wire_type(&statement);
            assert!(
                !reexports_protocol || public_data,
                "{} re-exports the canonical protocol crate: {statement}",
                path.display()
            );
            if contains_wire_type(&statement) {
                assert!(
                    compact.starts_with("useacacia_editor_protocol::"),
                    "{} imports wire DTOs outside the canonical protocol crate: {statement}",
                    path.display()
                );
            }
        }

        for alias in type_aliases(&source) {
            assert!(
                !contains_wire_type(&alias),
                "{} aliases a canonical wire DTO: {alias}",
                path.display()
            );
        }

        for wire_type in WIRE_TYPES {
            let retired_path = format!("acacia_editor::host::{wire_type}");
            assert!(
                !source.contains(&retired_path),
                "{} uses retired host DTO path `{retired_path}`",
                path.display()
            );
        }
    }
}
