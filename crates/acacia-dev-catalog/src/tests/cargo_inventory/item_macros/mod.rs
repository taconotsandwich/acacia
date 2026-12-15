use std::collections::BTreeSet;

use super::*;
use crate::cargo_inventory::FeaturePredicate;

/// The names of the tests the root `source`, written beside `files`, holds,
/// with each workspace library of `libraries` rooted at one of `files`; an
/// error names the root's directory `<dir>`.
fn tests(source: &str, files: &[(&str, &str)], libraries: &[(&str, &str)]) -> Result<Vec<String>, String> {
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
    let (gated, ungated) =
        FeaturePredicate::load_module_gates(&root, &BTreeSet::new(), &libraries).map_err(|error| {
            error
                .to_string()
                .replace(&directory.path().display().to_string(), "<dir>")
        })?;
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
    let library = "#[macro_export]\nmacro_rules! codec {\n    ($type:ty) => {\n        impl ::core::clone::Clone for $type {\n            fn clone(&self) -> Self {\n                ::core::unreachable!()\n            }\n        }\n    };\n}\n";
    let source = "struct Thing;\nlibrary::codec!(Thing);\n#[test]\nfn case() {}\n";
    let files = [("library/lib.rs", library)];
    assert_eq!(
        tests(source, &files, &[("library", "library/lib.rs")]).unwrap(),
        ["case"]
    );
    assert_eq!(
        tests(source, &files, &[]).unwrap_err(),
        "parse Cargo target source <dir>/target.rs: macro `codec!` in the crate root may expand to tests or modules, which cannot be modeled"
    );
}

#[test]
fn macros_that_may_add_tests_or_modules_are_refused() {
    for (definitions, found) in [
        (
            "macro_rules! made { () => { #[test] fn generated() {} }; }",
            "`made!` holds `#[test]`",
        ),
        (
            "macro_rules! made { () => { #[test_case(1)] fn generated(_: u8) {} }; }",
            "`made!` holds `#[test_case]`",
        ),
        (
            "macro_rules! made { () => { mod generated {} }; }",
            "`made!` holds a module",
        ),
        (
            "macro_rules! made { () => { other!(); }; }",
            "`made!` invokes `other!`, which cannot be resolved",
        ),
        (
            "macro_rules! inner { () => { #[tokio::test] async fn generated() {} }; }\nmacro_rules! made { () => { inner! {} }; }",
            "`inner!` holds `#[tokio::test]`",
        ),
    ] {
        let source = format!("{definitions}\nmade!();\n");
        assert_eq!(
            tests(&source, &[], &[]).unwrap_err(),
            format!(
                "parse Cargo target source <dir>/target.rs: macro `made!` in the crate root may expand to tests or modules, which cannot be modeled: {found}"
            ),
            "{definitions}"
        );
    }
}
