//! Shipped code finds the engine source through
//! `acacia_paths::engine_source_root`, which tells an installed engine from a
//! checkout. `env!("CARGO_MANIFEST_DIR")` names the checkout a crate was
//! compiled in, which an installed engine does not have, so in runtime- and
//! tooling-zone targets it may only name a file an `include_*!` embeds at
//! compile time. Test targets, test-only code and dev-zone crates are exempt
//! by what they are.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use acacia_dev_catalog::source_modules::{is_test_attribute, requires_test, walk};
use syn::{
    Attribute, ImplItem, Item, Macro, TraitItem,
    buffer::{Cursor, TokenBuffer},
    ext::IdentExt,
    visit::{self, Visit},
};

use crate::zones;

/// The crate that resolves the engine source root, and so the one place that
/// reads the checkout it was compiled in.
const ROOT_RESOLVER: &str = "acacia-paths";
const INCLUDES: [&str; 3] = ["include", "include_str", "include_bytes"];

#[test]
fn shipped_code_names_no_compile_time_checkout() {
    let metadata = zones::metadata();
    let root = metadata.workspace_root.as_std_path();
    let shipped = zones::tooling(&metadata);
    let roots = metadata
        .workspace_packages()
        .into_iter()
        .filter(|package| shipped.contains(&package.id) && package.name.as_str() != ROOT_RESOLVER)
        .flat_map(|package| &package.targets)
        .filter(|target| !(target.is_test() || target.is_bench() || target.is_example()))
        .map(|target| {
            target
                .src_path
                .as_std_path()
                .strip_prefix(root)
                .expect("a member target lies inside the workspace")
                .to_path_buf()
        })
        .collect::<Vec<PathBuf>>();
    let read = |path: &Path| fs::read_to_string(root.join(path)).ok();
    let tree = walk(&roots, read);
    assert!(
        tree.errors.is_empty(),
        "the module walk failed:\n{}",
        tree.errors.into_iter().collect::<Vec<_>>().join("\n")
    );
    let shipped_files = tree
        .placements
        .iter()
        .filter(|placement| !placement.test_only)
        .map(|placement| placement.file.as_path())
        .collect::<BTreeSet<_>>();
    let offenders = shipped_files
        .into_iter()
        .filter_map(|file| {
            let source = read(file).expect("the walk read every file it placed");
            let uses = manifest_dir_uses(&source);
            (uses > 0).then(|| format!("{}: {uses}", file.display()))
        })
        .collect::<Vec<_>>();
    assert!(
        offenders.is_empty(),
        "shipped code names the checkout it was compiled in with env!(\"CARGO_MANIFEST_DIR\"); \
         resolve it with acacia_paths::engine_source_root, or embed the file with include_*!:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_guard_counts_compile_time_roots_outside_embedded_files_and_test_code() {
    for (source, expected) in [
        ("fn f() -> &'static str { env!(\"CARGO_MANIFEST_DIR\") }", 1),
        (
            "fn f() -> Option<&'static str> { option_env!(\"CARGO_MANIFEST_DIR\") }",
            1,
        ),
        (
            "fn f() -> String { format!(\"{}/x\", env!(\"CARGO_MANIFEST_DIR\")) }",
            1,
        ),
        ("const P: &str = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/x\");", 1),
        (
            "struct S; impl S { fn f() -> &'static str { env!(\"CARGO_MANIFEST_DIR\") } }",
            1,
        ),
        ("trait T { fn f() -> &'static str { env!(\"CARGO_MANIFEST_DIR\") } }", 1),
        (
            "#[cfg(any(test, feature = \"x\"))] fn f() -> &'static str { env!(\"CARGO_MANIFEST_DIR\") }",
            1,
        ),
        (
            "const S: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/x\"));",
            0,
        ),
        (
            "const B: &[u8] = include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/x\"));",
            0,
        ),
        ("fn f() -> &'static str { env!(\"OUT_DIR\") }", 0),
        (
            "#[cfg(test)] fn f() -> &'static str { env!(\"CARGO_MANIFEST_DIR\") }",
            0,
        ),
        ("#[cfg(test)] mod tests { fn f() { env!(\"CARGO_MANIFEST_DIR\"); } }", 0),
        ("#[test] fn t() { env!(\"CARGO_MANIFEST_DIR\"); }", 0),
        (
            "struct S; impl S { #[cfg(test)] fn f() { env!(\"CARGO_MANIFEST_DIR\"); } }",
            0,
        ),
        ("trait T { #[cfg(test)] fn f() { env!(\"CARGO_MANIFEST_DIR\"); } }", 0),
        ("#![cfg(test)] fn f() { env!(\"CARGO_MANIFEST_DIR\"); }", 0),
        ("env!(\"CARGO_MANIFEST_DIR\")", 1),
    ] {
        assert_eq!(manifest_dir_uses(source), expected, "{source}");
    }
}

/// The `env!("CARGO_MANIFEST_DIR")` and `option_env!` reads in a module
/// file, or in an expression an `include!` splices, outside test-only code
/// and `include_*!` arguments.
fn manifest_dir_uses(source: &str) -> usize {
    let mut uses = ManifestDirUses::default();
    match syn::parse_file(source) {
        Ok(file) => uses.visit_file(&file),
        Err(error) => match syn::parse_str::<syn::Expr>(source) {
            Ok(expression) => uses.visit_expr(&expression),
            Err(_) => panic!("cannot parse a shipped source: {error}"),
        },
    }
    uses.0
}

#[derive(Default)]
struct ManifestDirUses(usize);

impl<'ast> Visit<'ast> for ManifestDirUses {
    fn visit_file(&mut self, file: &'ast syn::File) {
        if !test_only(&file.attrs) {
            visit::visit_file(self, file);
        }
    }

    fn visit_item(&mut self, item: &'ast Item) {
        if !test_only(item_attrs(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        let attrs = match item {
            ImplItem::Const(item) => &item.attrs,
            ImplItem::Fn(item) => &item.attrs,
            ImplItem::Type(item) => &item.attrs,
            ImplItem::Macro(item) => &item.attrs,
            _ => &Vec::new(),
        };
        if !test_only(attrs) {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        let attrs = match item {
            TraitItem::Const(item) => &item.attrs,
            TraitItem::Fn(item) => &item.attrs,
            TraitItem::Type(item) => &item.attrs,
            TraitItem::Macro(item) => &item.attrs,
            _ => &Vec::new(),
        };
        if !test_only(attrs) {
            visit::visit_trait_item(self, item);
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        let name = mac
            .path
            .segments
            .last()
            .map_or(String::new(), |segment| segment.ident.unraw().to_string());
        self.0 += invocation_uses(&name, TokenBuffer::new2(mac.tokens.clone()).begin());
    }
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|attribute| requires_test(attribute) || is_test_attribute(attribute))
}

fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

/// The reads in the macro `name!` invoked with `body`: none in an
/// `include_*!`, which embeds its file at compile time; one for an `env!` or
/// `option_env!` of the variable; the reads nested in any other body.
fn invocation_uses(name: &str, body: Cursor<'_>) -> usize {
    if INCLUDES.contains(&name) {
        return 0;
    }
    if matches!(name, "env" | "option_env")
        && body
            .literal()
            .is_some_and(|(literal, _)| literal.to_string() == "\"CARGO_MANIFEST_DIR\"")
    {
        return 1;
    }
    nested_uses(body)
}

fn nested_uses(mut cursor: Cursor<'_>) -> usize {
    let mut uses = 0;
    while !cursor.eof() {
        if let Some((ident, after)) = cursor.ident()
            && let Some((_, after)) = after.punct().filter(|(punct, _)| punct.as_char() == '!')
            && let Some((body, _, _, rest)) = after.any_group()
        {
            uses += invocation_uses(&ident.unraw().to_string(), body);
            cursor = rest;
        } else if let Some((inside, _, _, rest)) = cursor.any_group() {
            uses += nested_uses(inside);
            cursor = rest;
        } else {
            cursor = cursor.token_tree().expect("a token before the end").1;
        }
    }
    uses
}
