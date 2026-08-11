use std::{fs, path::Path};

use acacia_editor_protocol::routes::route_ids;

const RUST_PRODUCTION_ROOTS: &[&str] = &[
    "crates/acacia-editor/src",
    "crates/acacia-editor-host/src",
    "crates/acacia-editor-shell/src",
    "crates/acacia-editor-mcp/src",
    "crates/acacia-editor-cli/src",
    "crates/acacia-editor-protocol/src",
];

// These files keep raw JSON codec/transport fixtures in a conventional final
// `#[cfg(test)] mod tests`. They are intentionally not production route users.
const INLINE_TEST_FIXTURES: &[&str] = &[
    "crates/acacia-editor/src/protocol.rs",
    "crates/acacia-editor-host/src/control.rs",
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
                inline_test_fixture_production(relative, &source)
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
        "production route literals must be defined only by route registry modules:\n{}",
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

    let routes = route_ids().collect::<Vec<_>>();
    assert_eq!(
        source.matches("\"Acacia.Editor.").count(),
        routes.len(),
        "registry source must contain only one literal per route ID"
    );
    for route in routes {
        assert_eq!(
            source.matches(&format!("\"{}\"", route.api)).count(),
            1,
            "{} must have one exact canonical literal",
            route.constant
        );
    }
}

#[test]
fn generated_managed_route_file_is_the_only_csharp_route_literal_source() {
    let workspace = workspace_root();
    let generated = workspace.join("dotnet/Acacia/Editor/EditorRoutes.g.cs");
    let source = fs::read_to_string(generated).unwrap();
    let routes = route_ids().collect::<Vec<_>>();

    assert_eq!(
        source.matches("internal const string ").count(),
        routes.len()
    );
    for route in routes {
        assert!(
            source.contains(&format!(
                "internal const string {} = \"{}\";",
                route.constant, route.api
            )),
            "generated managed route file is missing {}",
            route.constant
        );
    }
}

#[test]
fn managed_csharp_production_uses_only_generated_route_literals() {
    let workspace = workspace_root();
    let editor_dir = workspace.join("dotnet/Acacia/Editor");
    let mut violations = Vec::new();
    visit_csharp_files(&editor_dir, &mut |path| {
        let relative = path.strip_prefix(&workspace).unwrap();
        if is_test_path(relative) || is_generated_managed_route_path(relative) {
            return;
        }
        let source = fs::read_to_string(path).unwrap();
        for route in route_ids() {
            if source.contains(&format!("\"{}\"", route.api)) {
                violations.push(format!("{} duplicates {}", path.display(), route.api));
            }
        }
    });

    assert!(
        violations.is_empty(),
        "managed C# production routes must use generated EditorRoutes constants:\n{}",
        violations.join("\n")
    );
}

fn visit_csharp_files(root: &Path, visit: &mut impl FnMut(&Path)) {
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            visit_csharp_files(&path, visit);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("cs") {
            visit(&path);
        }
    }
}

fn workspace_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}

fn inline_test_fixture_production<'a>(path: &Path, source: &'a str) -> &'a str {
    const MARKER: &str = "#[cfg(test)]\nmod tests {";

    let (production, test_module) = source.split_once(MARKER).unwrap_or_else(|| {
        panic!(
            "{} must contain the exact inline test module marker `{MARKER}`",
            path.display()
        )
    });
    let mut closer_end = 0;
    let found_closer = test_module.split_inclusive('\n').any(|line| {
        closer_end += line.len();
        line.strip_suffix('\n').unwrap_or(line) == "}"
    });
    assert!(
        found_closer,
        "{} inline test module must have a rustfmt-formatted column-zero `}}` closer",
        path.display()
    );
    assert!(
        test_module[closer_end..].chars().all(char::is_whitespace),
        "{} must contain only whitespace after its inline test module",
        path.display()
    );
    production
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
    path.components().any(|part| {
        part.as_os_str()
            .to_str()
            .is_some_and(|part| part.eq_ignore_ascii_case("tests"))
    }) || file_name == "tests.rs"
        || file_name.ends_with("_tests.rs")
}

fn is_generated_managed_route_path(path: &Path) -> bool {
    path == Path::new("dotnet/Acacia/Editor/EditorRoutes.g.cs")
}

fn is_registry_path(path: &Path) -> bool {
    path.starts_with("crates/acacia-editor-protocol/src/routes/registry")
}
