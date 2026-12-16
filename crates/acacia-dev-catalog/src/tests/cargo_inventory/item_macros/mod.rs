use std::collections::BTreeSet;

use super::*;
use crate::cargo_inventory::{CargoInventoryError, FeaturePredicate, ItemMacroRuleError, SourceModelError};

/// The names of the tests the root `source`, written beside `files`, holds,
/// with each workspace library of `libraries` rooted at one of `files`.
fn tests(source: &str, files: &[(&str, &str)], libraries: &[(&str, &str)]) -> Result<Vec<String>, CargoInventoryError> {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("target.rs");
    std::fs::write(&root, source).unwrap();
    for (file, contents) in files {
        let file = directory.path().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, contents).unwrap();
    }
    let libraries = MacroLibraries(
        libraries
            .iter()
            .map(|(name, file)| ((*name).to_owned(), directory.path().join(file)))
            .collect(),
    );
    let (gated, ungated) = FeaturePredicate::load_module_gates(&root, &BTreeSet::new(), &libraries)?;
    Ok(gated
        .into_values()
        .flat_map(|module| module.tests)
        .chain(ungated)
        .map(|test| test.name)
        .collect())
}

/// A macro that defines a type through a recursive rule and a standard
/// macro, and nothing else.
const MAKE: &str = r#"
#[macro_export]
macro_rules! make {
    ($name:ident) => {
        $crate::make!($name, stringify!($name));
    };
    ($name:ident, $label:expr) => {
        pub struct $name;

        impl $name {
            pub fn label() -> &'static str {
                $label
            }
        }
    };
}
"#;

#[test]
fn macros_that_define_only_items_are_walked_past() {
    // The definition sits in a module the walk reaches after the use.
    let names = tests(
        "mod uses;\nmod support;\n",
        &[
            (
                "uses.rs",
                "use crate::make;\nmake!(Thing);\nthread_local! { static VALUE: u8 = 0; }\n#[test]\nfn case() {}\n",
            ),
            ("support.rs", MAKE),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(names, ["uses::case"]);
}

#[test]
fn workspace_library_macros_resolve_through_the_crate_name() {
    let library = "\
        #[macro_export]\n\
        macro_rules! codec {\n\
            ($type:ty) => {\n\
                impl ::core::clone::Clone for $type {\n\
                    fn clone(&self) -> Self {\n\
                        ::core::unreachable!()\n\
                    }\n\
                }\n\
            };\n\
        }\n";
    let source = "struct Thing;\nlibrary::codec!(Thing);\n#[test]\nfn case() {}\n";
    let files = [("library/lib.rs", library)];
    assert_eq!(
        tests(source, &files, &[("library", "library/lib.rs")]).unwrap(),
        ["case"]
    );
    let unresolved = tests(source, &files, &[]).unwrap_err();
    assert!(
        matches!(
            &unresolved,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnresolvedItemMacro { scope },
            } if path.ends_with("target.rs") && scope == "macro `codec!` in the crate root"
        ),
        "{unresolved:?}"
    );
}

#[test]
fn macros_that_may_add_tests_or_modules_are_refused() {
    let run = |definitions: &str| {
        let source = format!("{definitions}\nmade!();\n");
        tests(&source, &[], &[]).unwrap_err()
    };

    let holds_test = run("macro_rules! made { () => { #[test] fn generated() {} }; }");
    assert!(
        matches!(
            &holds_test,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnmodeledItemMacro {
                    scope,
                    source: ItemMacroRuleError::HoldsAttribute { macro_name, attribute },
                },
            } if path.ends_with("target.rs")
                && scope == "macro `made!` in the crate root"
                && macro_name == "made"
                && attribute == "test"
        ),
        "{holds_test:?}"
    );

    let holds_generator = run("macro_rules! made { () => { #[test_case(1)] fn generated(_: u8) {} }; }");
    assert!(
        matches!(
            &holds_generator,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnmodeledItemMacro {
                    scope,
                    source: ItemMacroRuleError::HoldsAttribute { macro_name, attribute },
                },
            } if path.ends_with("target.rs")
                && scope == "macro `made!` in the crate root"
                && macro_name == "made"
                && attribute == "test_case"
        ),
        "{holds_generator:?}"
    );

    let holds_module = run("macro_rules! made { () => { mod generated {} }; }");
    assert!(
        matches!(
            &holds_module,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnmodeledItemMacro {
                    scope,
                    source: ItemMacroRuleError::HoldsModule { macro_name },
                },
            } if path.ends_with("target.rs")
                && scope == "macro `made!` in the crate root"
                && macro_name == "made"
        ),
        "{holds_module:?}"
    );

    let unresolved_call = run("macro_rules! made { () => { other!(); }; }");
    assert!(
        matches!(
            &unresolved_call,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnmodeledItemMacro {
                    scope,
                    source: ItemMacroRuleError::UnresolvedInvocation { macro_name, invoked },
                },
            } if path.ends_with("target.rs")
                && scope == "macro `made!` in the crate root"
                && macro_name == "made"
                && invoked == "other"
        ),
        "{unresolved_call:?}"
    );

    let nested_test = run(
        "macro_rules! inner { () => { #[tokio::test] async fn generated() {} }; }\n\
         macro_rules! made { () => { inner! {} }; }",
    );
    assert!(
        matches!(
            &nested_test,
            CargoInventoryError::SourceModel {
                path,
                source: SourceModelError::UnmodeledItemMacro {
                    scope,
                    source: ItemMacroRuleError::HoldsAttribute { macro_name, attribute },
                },
            } if path.ends_with("target.rs")
                && scope == "macro `made!` in the crate root"
                && macro_name == "inner"
                && attribute == "tokio::test"
        ),
        "{nested_test:?}"
    );
}

#[test]
fn broken_library_macro_source_preserves_parse_error_chain() {
    let error = tests(
        "library::codec!();\n",
        &[("library/lib.rs", "fn broken(")],
        &[("library", "library/lib.rs")],
    )
    .unwrap_err();
    assert!(
        matches!(
            &error,
            CargoInventoryError::SourceModel {
                source: SourceModelError::UnmodeledItemMacro {
                    source: ItemMacroRuleError::MacroDefinition(inner),
                    ..
                },
                ..
            } if matches!(
                inner.as_ref(),
                CargoInventoryError::ParseSource { path, .. } if path.ends_with("library/lib.rs")
            )
        ),
        "{error:?}"
    );
    let source_model = std::error::Error::source(&error).expect("SourceModelError source");
    let rule = source_model.source().expect("ItemMacroRuleError source");
    let inner = rule.source().expect("CargoInventoryError source");
    assert!(inner.source().is_some(), "syn::Error source");
}
