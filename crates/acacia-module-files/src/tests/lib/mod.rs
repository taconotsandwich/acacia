use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::*;

/// Where the `mod` item `source`, declared in `context`, resolves when
/// `files` exist: `inline <dir>` or `file <path>`.
fn declare(context: &ModuleContext, source: &str, files: &[&str]) -> Result<String, ModuleDeclareError> {
    let files = files.iter().map(PathBuf::from).collect::<BTreeSet<_>>();
    let item = syn::parse_str::<ItemMod>(source).expect("a mod item");
    let declaration = context.declare(&item, |path| files.contains(path))?;
    Ok(match declaration.module {
        DeclaredModule::Inline(inner) => format!("inline {}", inner.dir.display()),
        DeclaredModule::File(file, _) => format!("file {}", file.display()),
    })
}

/// The context of the file `mod name;` loads from `context`.
fn child(context: &ModuleContext, name: &str, file: &str) -> ModuleContext {
    let item = syn::parse_str::<ItemMod>(&format!("mod {name};")).expect("a mod item");
    match context
        .declare(&item, |path| path == Path::new(file))
        .expect("a resolved module")
        .module
    {
        DeclaredModule::File(_, context) => context,
        DeclaredModule::Inline(_) => panic!("`mod {name};` is out of line"),
    }
}

fn mac(source: &str) -> Macro {
    syn::parse_str::<syn::ItemMacro>(source).expect("an item macro").mac
}

#[test]
fn a_mod_item_loads_the_file_rustc_loads() {
    let root = ModuleContext::mod_rs(Path::new("c/src/lib.rs"));
    assert_eq!(
        declare(&root, "mod a;", &["c/src/a.rs"]),
        Ok("file c/src/a.rs".to_owned())
    );
    assert_eq!(
        declare(&root, "mod a;", &["c/src/a/mod.rs"]),
        Ok("file c/src/a/mod.rs".to_owned())
    );
    assert_eq!(
        declare(&root, "mod r#type;", &["c/src/type.rs"]),
        Ok("file c/src/type.rs".to_owned())
    );
    let a = child(&root, "a", "c/src/a.rs");
    for (context, source, expected) in [
        // A non-mod-rs file's submodules live in the directory it names.
        (&a, "mod b;", "file c/src/a/b.rs"),
        // `#[path]` outside an inline module resolves against the file's
        // own directory.
        (&a, "#[path = \"x/y.rs\"] mod b;", "file c/src/x/y.rs"),
        (&a, "#[path = \"../z.rs\"] mod b;", "file c/z.rs"),
        (&a, "#[r#path = \"x/y.rs\"] mod b;", "file c/src/x/y.rs"),
        (&a, "mod m {}", "inline c/src/a/m"),
        (&root, "#[path = \"d\"] mod m {}", "inline c/src/d"),
        (&root.block(), "#[path = \"t.rs\"] mod t;", "file c/src/t.rs"),
    ] {
        assert_eq!(
            declare(context, source, &["c/src/a/b.rs"]),
            Ok(expected.to_owned()),
            "{source}"
        );
    }
    let item = syn::parse_str::<ItemMod>("mod m { }").unwrap();
    let DeclaredModule::Inline(inline) = a.declare(&item, |_| false).unwrap().module else {
        panic!("an inline module");
    };
    assert_eq!(
        declare(&inline, "mod n;", &["c/src/a/m/n.rs"]),
        Ok("file c/src/a/m/n.rs".to_owned())
    );
    assert_eq!(
        declare(&inline, "#[path = \"p.rs\"] mod p;", &[]),
        Ok("file c/src/a/m/p.rs".to_owned())
    );
}

#[test]
fn a_mod_item_rustc_cannot_place_is_an_error() {
    let root = ModuleContext::mod_rs(Path::new("c/src/lib.rs"));
    for (context, source, files, expected_error, expected_display) in [
        (
            &root,
            "mod a;",
            &["c/src/a.rs", "c/src/a/mod.rs"][..],
            ModuleDeclareError::AmbiguousFile {
                name: "a".to_owned(),
                flat: PathBuf::from("c/src/a.rs"),
                nested: PathBuf::from("c/src/a/mod.rs"),
            },
            "`mod a;` resolves to both of c/src/a.rs and c/src/a/mod.rs",
        ),
        (
            &root,
            "mod a;",
            &[],
            ModuleDeclareError::MissingFile {
                name: "a".to_owned(),
                flat: PathBuf::from("c/src/a.rs"),
                nested: PathBuf::from("c/src/a/mod.rs"),
            },
            "`mod a;` resolves to neither of c/src/a.rs and c/src/a/mod.rs",
        ),
        (
            &root.block(),
            "mod b;",
            &["c/src/b.rs"],
            ModuleDeclareError::OutOfLineInBlock { name: "b".to_owned() },
            "`mod b;` inside a block loads no file without #[path]",
        ),
        (
            &root,
            "#[cfg_attr(test, cfg_attr(unix, path = \"x.rs\"))] mod a;",
            &["c/src/a.rs"],
            ModuleDeclareError::ConditionalPath { name: "a".to_owned() },
            "`mod a` takes its path from cfg_attr, which cannot be resolved",
        ),
        (
            &root,
            "#[r#cfg_attr(test, r#path = \"x.rs\")] mod a;",
            &["c/src/a.rs"],
            ModuleDeclareError::ConditionalPath { name: "a".to_owned() },
            "`mod a` takes its path from cfg_attr, which cannot be resolved",
        ),
        (
            &root,
            "#[path = concat!(\"x\", \".rs\")] mod a;",
            &["c/src/a.rs"],
            ModuleDeclareError::NonLiteralPath { name: "a".to_owned() },
            "`mod a`: `path` must be a string literal",
        ),
    ] {
        let error = declare(context, source, files).unwrap_err();
        assert_eq!(error, expected_error);
        assert_eq!(error.to_string(), expected_display);
    }
}

#[test]
fn include_resolves_against_the_including_files_directory() {
    let file = Path::new("c/src/a/b.rs");
    for (source, expected) in [
        (
            "include!(\"inc/part.rs\");",
            Some(("inc/part.rs", "c/src/a/inc/part.rs")),
        ),
        ("std::include!(\"../x.rs\");", Some(("../x.rs", "c/src/x.rs"))),
        ("::core::include!(\"y.rs\");", Some(("y.rs", "c/src/a/y.rs"))),
        ("r#include!(\"z.rs\");", Some(("z.rs", "c/src/a/z.rs"))),
        ("include!(concat!(env!(\"OUT_DIR\"), \"/gen.rs\"));", None),
        ("include_str!(\"a.rs\");", None),
    ] {
        assert_eq!(
            included_file(file, &mac(source)),
            expected.map(|(literal, path)| (literal.to_owned(), PathBuf::from(path))),
            "{source}"
        );
    }
}

#[test]
fn module_wiring_inside_a_macro_is_found() {
    for (source, expected) in [
        (
            "macro_rules! m { ($name:ident) => { mod $name; }; }",
            Some("an out-of-line module"),
        ),
        ("wrapped! { #[path = \"y.rs\"] mod y; }", Some("a #[path] attribute")),
        ("wrapped! { fn f() { include!(\"x.rs\"); } }", Some("an include!")),
        ("wrapped! { r#include!(\"x.rs\"); }", Some("an include!")),
        ("wrapped! { #[r#path = \"y.rs\"] mod y; }", Some("a #[path] attribute")),
        ("wrapped! { mod inline {} fn include() {} }", None),
    ] {
        assert_eq!(hidden_wiring(&mac(source)), expected, "{source}");
    }
}

#[test]
fn include_is_named_by_its_built_in_paths_only() {
    for (source, expected) in [
        ("include!(concat!(\"a\", \".rs\"));", true),
        ("::std::include!(\"a.rs\");", true),
        ("r#include!(\"a.rs\");", true),
        ("crate::include!(\"a.rs\");", false),
        ("include_str!(\"a.rs\");", false),
    ] {
        assert_eq!(is_include(&mac(source)), expected, "{source}");
    }
    for (source, expected) in [
        ("use std::include as inject;", true),
        ("use std::{include as inject, vec};", true),
        ("use std::include;", false),
        ("use crate::include::*;", false),
    ] {
        let item = syn::parse_str::<syn::ItemUse>(source).expect("a use item");
        assert_eq!(aliases_include(&item.tree), expected, "{source}");
    }
}

#[test]
fn attributes_inside_a_macro_are_found_at_any_depth() {
    let attributes = macro_attributes(&mac(
        "wrapped! { #[cfg(test)] mod tests { #![allow(unused)] #[r#test] fn t() {} } \
         #(#quoted)* #[path = $file] mod m {} }",
    ))
    .iter()
    .map(meta_text)
    .collect::<Vec<_>>();
    assert_eq!(attributes, ["cfg(test)", "allow(unused)", "r#test"]);
}

fn meta_text(meta: &Meta) -> String {
    match meta {
        Meta::Path(path) => path_text(path),
        Meta::List(list) => format!("{}({})", path_text(&list.path), list.tokens),
        Meta::NameValue(value) => format!("{} = ..", path_text(&value.path)),
    }
}

fn path_text(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}
