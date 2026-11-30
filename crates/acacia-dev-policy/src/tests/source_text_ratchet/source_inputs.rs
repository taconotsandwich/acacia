use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use super::{
    for_each_source_scope, functions_with_declared_modules, source_text_inventory,
    test_inventory::{DeclaredModules, normalized_path},
};

pub(super) fn inventory(
    sources: &[(PathBuf, String)],
    files: &[PathBuf],
    modules: &DeclaredModules,
) -> Result<Vec<(String, String)>, String> {
    let mut functions = Vec::new();
    let mut apis = BTreeSet::new();
    for_each_source_scope(sources, |parsed, _| {
        functions.extend(functions_with_declared_modules(parsed, modules));
        apis.extend(super::api_boundary::production_apis(parsed, modules));
    })?;
    let test_files = functions
        .iter()
        .filter(|function| function.test_call_site.is_some())
        .map(|function| function.source_path.clone())
        .collect::<BTreeSet<_>>();
    // Standalone files under a test or fixture tree are authored inputs. Rust modules and
    // integration-test entry points remain repository source, even inside that tree.
    let fixtures = files
        .iter()
        .filter(|path| {
            let authored_input_path = path.components().any(|part| {
                part.as_os_str()
                    .to_str()
                    .is_some_and(|name| name == "tests" || name.eq_ignore_ascii_case("fixtures"))
            });
            let source_module = modules.contains_key(*path)
                || test_files.contains(*path)
                || matches!(
                    path.file_name().and_then(|name| name.to_str()),
                    Some("lib.rs" | "main.rs" | "build.rs")
                )
                || (path.extension().is_some_and(|extension| extension == "rs")
                    && path
                        .parent()
                        .and_then(Path::file_name)
                        .is_some_and(|name| name == "tests"));
            authored_input_path && !source_module
        })
        .collect::<BTreeSet<_>>();
    for function in &mut functions {
        // Calling a production API tests its returned product. Embedded source
        // templates used by a generator are implementation details of that call.
        // Direct includes and test-only helpers still count as source inspection.
        if apis.contains(&function.id) {
            function.includes_source_text = false;
            function.references.clear();
            continue;
        }
        let parent = function.source_path.parent().unwrap_or_else(|| Path::new(""));
        function.includes_source_text |= function.included_files.iter().any(|included| {
            let included = normalized_path(parent.join(included));
            included == function.source_path || !fixtures.contains(&included)
        });
    }
    Ok(source_text_inventory(&functions))
}

#[cfg(test)]
mod tests {
    use super::super::inventory_from_sources;

    #[test]
    fn capitalized_fixture_directories_do_not_hide_csharp_source() {
        let actual = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
#[test]
fn fixture_contract() {
    assert_eq!(run(), include_str!("../../../dotnet/Engine/Tests/Fixtures/parity.json"));
}
#[test]
fn source_contract() {
    assert!(include_str!("../../../dotnet/Engine/Tests/Contract.cs").contains("expected"));
}
"#,
            ),
            ("dotnet/Engine/Tests/Fixtures/parity.json", ""),
            ("dotnet/Engine/Tests/Contract.cs", ""),
        ])
        .unwrap();
        assert_eq!(actual, [("crates/example/src/lib.rs".into(), "source_contract".into())]);
    }

    #[test]
    fn authored_fixture_inputs_are_not_implementation_inspections() {
        let actual = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
#[path = "tests/contracts.rs"]
mod tests;
"#,
            ),
            (
                "crates/example/src/tests/contracts.rs",
                r#"
const PLUGIN: &str = include_str!("fixtures/plugin.rs");
fn stage(root: &Path) {
    for (name, source) in [("plugin.rs", PLUGIN), ("world", include_str!("fixtures/world.acacia"))] {
        std::fs::write(root.join(name), source).unwrap();
    }
}
#[test]
fn runs_authored_plugin() {
    stage(root());
    assert_eq!(run_plugin(root()), 42);
    assert_eq!(read_world(root()), include_str!("fixtures/world.acacia"));
}
"#,
            ),
            ("crates/example/src/tests/fixtures/plugin.rs", "fn run() -> i32 { 42 }"),
            ("crates/example/src/tests/fixtures/world.acacia", ""),
        ])
        .unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn fixture_use_does_not_hide_repository_inspection_in_the_same_helper() {
        let actual = inventory_from_sources(&[
            (
                "crates/example/tests/contract.rs",
                r#"
fn stage() {
    fs::write("plugin.rs", include_str!("fixtures/plugin.rs")).unwrap();
    assert!(include_str!("../src/engine.rs").contains("register"));
}
#[test]
fn contract() { stage(); }
"#,
            ),
            ("crates/example/tests/fixtures/plugin.rs", ""),
            ("crates/example/src/engine.rs", ""),
        ])
        .unwrap();
        assert_eq!(
            actual,
            [("crates/example/tests/contract.rs".into(), "contract::contract".into())]
        );
    }

    #[test]
    fn test_modules_and_entry_points_are_source_even_when_included_as_text() {
        let actual = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
#[path = "tests/contracts.rs"] mod tests;
"#,
            ),
            (
                "crates/example/src/tests/contracts.rs",
                r#"
mod helper;
#[test]
fn contract() {
    assert!(include_str!("helper.rs").contains("expected"));
}
#[test]
fn integration_contract() {
    assert!(include_str!("../../tests/integration.rs").contains("expected"));
}
"#,
            ),
            ("crates/example/src/tests/helper.rs", ""),
            ("crates/example/tests/integration.rs", ""),
        ])
        .unwrap();
        assert_eq!(
            actual,
            [
                ("crates/example/src/tests/contracts.rs".into(), "tests::contract".into()),
                (
                    "crates/example/src/tests/contracts.rs".into(),
                    "tests::integration_contract".into()
                ),
            ]
        );
    }

    #[test]
    fn path_and_include_redirects_do_not_turn_source_modules_into_fixtures() {
        let actual = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
#[path = "tests/fixtures/redirected.rs"] mod redirected;
include!("tests/fixtures/spliced.rs");
#[test]
fn redirected_contract() { assert!(include_str!("tests/fixtures/redirected.rs").contains("expected")); }
#[test]
fn spliced_contract() { assert!(include_str!("tests/fixtures/spliced.rs").contains("expected")); }
"#,
            ),
            ("crates/example/src/tests/fixtures/redirected.rs", ""),
            ("crates/example/src/tests/fixtures/spliced.rs", ""),
        ])
        .unwrap();
        assert_eq!(actual.len(), 2, "{actual:?}");
    }

    #[test]
    fn unknown_inputs_and_normalized_paths_remain_conservative() {
        let actual = inventory_from_sources(&[
            (
                "crates/example/tests/contract.rs",
                r#"
#[test]
fn unknown_contract() { assert!(include_str!("fixtures/unknown.rs").contains("expected")); }
#[test]
fn dynamic_contract() { assert!(include_str!(concat!("fixtures/", "plugin.rs")).contains("expected")); }
#[test]
fn escaped_contract() { assert!(include_str!("fixtures/../../src/engine.rs").contains("expected")); }
"#,
            ),
            ("crates/example/tests/fixtures/plugin.rs", ""),
            ("crates/example/src/engine.rs", ""),
        ])
        .unwrap();
        assert_eq!(actual.len(), 3, "{actual:?}");
    }
}
