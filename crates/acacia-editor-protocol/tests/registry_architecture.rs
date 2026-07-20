use std::{fs, path::Path};

use acacia_editor_protocol::routes::route_specs;

const RUST_PRODUCTION_ROOTS: &[&str] = &[
    "crates/acacia-editor/src",
    "crates/acacia-editor-shell/src",
    "crates/acacia-editor-mcp/src",
    "crates/acacia-editor-cli/src",
    "crates/acacia-editor-protocol/src",
];

// These files keep raw JSON codec/transport fixtures in a conventional final
// `#[cfg(test)] mod tests`. They are intentionally not production route users.
const INLINE_TEST_FIXTURES: &[&str] = &[
    "crates/acacia-editor/src/protocol.rs",
    "crates/acacia-editor-shell/src/control.rs",
    "crates/acacia-editor-cli/src/editor.rs",
];

const MANAGED_ASSEMBLY_IDENTITIES: &[&str] = &[
    "Acacia.Editor.dll",
    "Acacia.Editor.runtimeconfig.json",
    "Acacia.Editor.EditorPluginBootstrap, Acacia.Editor",
];

#[test]
fn production_rust_route_literals_live_only_in_the_protocol_registry() {
    let workspace = workspace_root();
    let mut violations = Vec::new();
    for relative_root in RUST_PRODUCTION_ROOTS {
        visit_rust_files(&workspace.join(relative_root), &mut |path| {
            let relative = path.strip_prefix(&workspace).unwrap();
            if is_test_path(relative) || is_registry_path(relative) {
                return;
            }

            let source = fs::read_to_string(path).unwrap();
            let relative_text = relative.to_string_lossy();
            let production = if INLINE_TEST_FIXTURES.contains(&relative_text.as_ref()) {
                source
                    .split_once("#[cfg(test)]\nmod tests")
                    .map_or(source.as_str(), |(production, _)| production)
            } else {
                source.as_str()
            };
            for (line_index, line) in production.lines().enumerate() {
                let is_managed_identity = MANAGED_ASSEMBLY_IDENTITIES
                    .iter()
                    .any(|identity| line.contains(identity));
                if line.contains("Acacia.Editor.") && !is_managed_identity {
                    violations.push(format!(
                        "{}:{}: {}",
                        relative.display(),
                        line_index + 1,
                        line.trim()
                    ));
                }
            }
        });
    }

    assert!(
        violations.is_empty(),
        "production route literals must be defined only by RouteSpec registry modules:\n{}",
        violations.join("\n")
    );
}

#[test]
fn every_registered_api_has_exactly_one_canonical_literal() {
    let registry = workspace_root().join("crates/acacia-editor-protocol/src/routes/registry");
    let mut source = String::new();
    visit_rust_files(&registry, &mut |path| {
        source.push_str(&fs::read_to_string(path).unwrap());
        source.push('\n');
    });

    let specs = route_specs().collect::<Vec<_>>();
    assert_eq!(
        source.matches("\"Acacia.Editor.").count(),
        specs.len(),
        "registry source must contain only its one literal per RouteSpec"
    );
    for spec in specs {
        assert_eq!(
            source.matches(&format!("\"{}\"", spec.api)).count(),
            1,
            "{} must have one exact canonical literal",
            spec.api
        );
    }
}

#[test]
fn native_csharp_transport_does_not_duplicate_registered_route_literals() {
    let workspace = workspace_root();
    let editor_dir = workspace.join("dotnet/Acacia/Editor");
    let mut violations = Vec::new();
    for entry in fs::read_dir(editor_dir).unwrap() {
        let path = entry.unwrap().path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !name.starts_with("NativeEditorHost")
            || path.extension().and_then(|ext| ext.to_str()) != Some("cs")
        {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        for spec in route_specs() {
            if source.contains(&format!("\"{}\"", spec.api)) {
                violations.push(format!("{} duplicates {}", path.display(), spec.api));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "native C# transport routes must be symbol-derived instead of duplicating RouteSpec APIs:\n{}",
        violations.join("\n")
    );
}

fn workspace_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}

fn visit_rust_files(root: &Path, visit: &mut impl FnMut(&Path)) {
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            visit_rust_files(&path, visit);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            visit(&path);
        }
    }
}

fn is_test_path(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    path.components().any(|part| part.as_os_str() == "tests")
        || file_name == "tests.rs"
        || file_name.ends_with("_tests.rs")
}

fn is_registry_path(path: &Path) -> bool {
    path.starts_with("crates/acacia-editor-protocol/src/routes/registry")
}
