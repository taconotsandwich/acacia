use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use syn::ext::IdentExt;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, Item, Lit, Meta, Token};

#[derive(Clone)]
enum CfgExpr {
    Atom(String),
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
}

impl CfgExpr {
    fn from_meta(meta: &Meta) -> Self {
        let Meta::List(list) = meta else {
            return Self::Atom(meta_key(meta));
        };
        let name = path_key(&list.path);
        if !matches!(name.as_str(), "all" | "any" | "not") {
            return Self::Atom(meta_key(meta));
        }
        let nested = Punctuated::<Meta, Token![,]>::parse_terminated
            .parse2(list.tokens.clone())
            .expect("parse cfg predicate");
        let mut nested = nested.iter().map(Self::from_meta).collect::<Vec<_>>();
        match name.as_str() {
            "all" => Self::All(nested),
            "any" => Self::Any(nested),
            "not" => {
                assert_eq!(nested.len(), 1, "cfg(not(...)) must have one predicate");
                Self::Not(Box::new(nested.remove(0)))
            }
            _ => unreachable!(),
        }
    }

    fn collect_atoms(&self, atoms: &mut BTreeSet<String>) {
        match self {
            Self::Atom(atom) if atom != "test" => {
                atoms.insert(atom.clone());
            }
            Self::Atom(_) => {}
            Self::All(children) | Self::Any(children) => {
                for child in children {
                    child.collect_atoms(atoms);
                }
            }
            Self::Not(child) => child.collect_atoms(atoms),
        }
    }

    fn evaluate(&self, values: &BTreeMap<String, bool>) -> bool {
        match self {
            Self::Atom(atom) if atom == "test" => false,
            Self::Atom(atom) => values.get(atom).copied().unwrap_or(true),
            Self::All(children) => children.iter().all(|child| child.evaluate(values)),
            Self::Any(children) => children.iter().any(|child| child.evaluate(values)),
            Self::Not(child) => !child.evaluate(values),
        }
    }

    fn can_be_true_in_production(&self) -> bool {
        let mut atoms = BTreeSet::new();
        self.collect_atoms(&mut atoms);
        if atoms.len() > 16 {
            return true;
        }
        let atoms = atoms.into_iter().collect::<Vec<_>>();
        (0..1usize << atoms.len()).any(|assignment| {
            let values = atoms
                .iter()
                .enumerate()
                .map(|(index, atom)| (atom.clone(), assignment & (1 << index) != 0))
                .collect();
            self.evaluate(&values)
        })
    }

    fn requires_test(&self) -> bool {
        !self.can_be_true_in_production()
    }
}

fn path_key(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|segment| segment.ident.unraw().to_string())
        .collect::<Vec<_>>()
        .join("::")
}

fn meta_key(meta: &Meta) -> String {
    match meta {
        Meta::Path(path) => path_key(path),
        Meta::NameValue(value) => {
            let rendered = match &value.value {
                syn::Expr::Lit(literal) => match &literal.lit {
                    Lit::Str(value) => value.value(),
                    Lit::Bool(value) => value.value.to_string(),
                    Lit::Byte(value) => value.value().to_string(),
                    Lit::ByteStr(value) => format!("{:?}", value.value()),
                    Lit::Char(value) => value.value().to_string(),
                    Lit::Float(value) => value.base10_digits().to_string(),
                    Lit::Int(value) => value.base10_digits().to_string(),
                    Lit::Verbatim(value) => value.to_string(),
                    _ => "<literal>".to_string(),
                },
                _ => "<expression>".to_string(),
            };
            format!("{}={rendered}", path_key(&value.path))
        }
        Meta::List(list) => format!("{}({})", path_key(&list.path), list.tokens),
    }
}

pub(super) fn attributes_require_test(attributes: &[Attribute]) -> bool {
    let cfgs = attribute_cfg_constraints(attributes);
    !cfgs.is_empty() && CfgExpr::All(cfgs).requires_test()
}

fn attribute_cfg_constraints(attributes: &[Attribute]) -> Vec<CfgExpr> {
    let mut cfgs = Vec::new();
    for attribute in attributes {
        collect_cfg_constraints(&attribute.meta, CfgExpr::All(Vec::new()), &mut cfgs);
    }
    cfgs
}

fn collect_cfg_constraints(meta: &Meta, activation: CfgExpr, constraints: &mut Vec<CfgExpr>) {
    let Meta::List(list) = meta else {
        return;
    };
    if path_key(&list.path) == "cfg" {
        let predicates = Punctuated::<Meta, Token![,]>::parse_terminated
            .parse2(list.tokens.clone())
            .expect("parse cfg attribute");
        assert_eq!(predicates.len(), 1, "cfg must have one predicate");
        constraints.push(CfgExpr::Any(vec![
            CfgExpr::Not(Box::new(activation)),
            CfgExpr::from_meta(&predicates[0]),
        ]));
        return;
    }
    if path_key(&list.path) != "cfg_attr" {
        return;
    }
    let attributes = Punctuated::<Meta, Token![,]>::parse_terminated
        .parse2(list.tokens.clone())
        .expect("parse cfg_attr");
    let mut attributes = attributes.iter();
    let condition = attributes.next().expect("cfg_attr predicate");
    let activation = CfgExpr::All(vec![activation, CfgExpr::from_meta(condition)]);
    for attribute in attributes {
        collect_cfg_constraints(attribute, activation.clone(), constraints);
    }
}

fn explicit_path(attributes: &[Attribute]) -> Option<PathBuf> {
    attributes.iter().find_map(|attribute| {
        if path_key(attribute.path()) != "path" {
            return None;
        }
        let Meta::NameValue(value) = &attribute.meta else {
            panic!("path attribute must use a string value");
        };
        let syn::Expr::Lit(literal) = &value.value else {
            panic!("path attribute must use a string literal");
        };
        let Lit::Str(path) = &literal.lit else {
            panic!("path attribute must use a string literal");
        };
        Some(PathBuf::from(path.value()))
    })
}

fn reject_conditional_path(attributes: &[Attribute], source: &Path) {
    let reachability = CfgExpr::All(attribute_cfg_constraints(attributes));
    for attribute in attributes {
        if path_key(attribute.path()) != "cfg_attr" {
            continue;
        }
        if meta_sets_production_path(&attribute.meta, CfgExpr::All(Vec::new()), &reachability) {
            panic!(
                "{} uses cfg_attr(path = ...), which production source discovery cannot omit safely",
                source.display()
            );
        }
    }
}

fn meta_path(meta: &Meta) -> &syn::Path {
    match meta {
        Meta::Path(path) => path,
        Meta::NameValue(value) => &value.path,
        Meta::List(list) => &list.path,
    }
}

fn meta_sets_production_path(meta: &Meta, activation: CfgExpr, reachability: &CfgExpr) -> bool {
    if path_key(meta_path(meta)) == "path" {
        return CfgExpr::All(vec![reachability.clone(), activation]).can_be_true_in_production();
    }
    let Meta::List(list) = meta else {
        return false;
    };
    if path_key(&list.path) != "cfg_attr" {
        return false;
    }
    let attributes = Punctuated::<Meta, Token![,]>::parse_terminated
        .parse2(list.tokens.clone())
        .expect("parse nested cfg_attr");
    let mut attributes = attributes.iter();
    let condition = attributes.next().expect("cfg_attr predicate");
    let activation = CfgExpr::All(vec![activation, CfgExpr::from_meta(condition)]);
    attributes
        .any(|attribute| meta_sets_production_path(attribute, activation.clone(), reachability))
}

fn is_include(mac: &syn::Macro) -> bool {
    mac.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident.unraw() == "include")
}

fn allowed_item_macro(mac: &syn::Macro) -> bool {
    let path = path_key(&mac.path);
    path == "slint::include_modules"
        || (path == "macro_rules"
            && !mac
                .tokens
                .to_string()
                .split_whitespace()
                .any(|token| matches!(token, "mod" | "include")))
}

fn use_tree_aliases_include(tree: &syn::UseTree) -> bool {
    match tree {
        syn::UseTree::Path(path) => use_tree_aliases_include(&path.tree),
        syn::UseTree::Rename(rename) => rename.ident.unraw() == "include",
        syn::UseTree::Group(group) => group.items.iter().any(use_tree_aliases_include),
        syn::UseTree::Name(_) | syn::UseTree::Glob(_) => false,
    }
}

struct ModuleGraph {
    visited: HashSet<PathBuf>,
    sources: Vec<PathBuf>,
}

fn item_attributes(item: &Item) -> &[Attribute] {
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

struct UnsupportedNestedSource<'a> {
    source: &'a Path,
}

impl<'ast> Visit<'ast> for UnsupportedNestedSource<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if attributes_require_test(item_attributes(item)) {
            return;
        }
        if let Item::Use(item) = item {
            assert!(
                !use_tree_aliases_include(&item.tree),
                "{} aliases include!, which production source discovery cannot follow",
                self.source.display()
            );
        }
        if let Item::Macro(item) = item {
            assert!(
                allowed_item_macro(&item.mac),
                "{} uses an opaque production item macro `{}`",
                self.source.display(),
                path_key(&item.mac.path)
            );
        }
        visit::visit_item(self, item);
    }

    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !attributes_require_test(&module.attrs) && module.content.is_none() {
            panic!(
                "{} contains block-local file module `{}`, which must be audited",
                self.source.display(),
                module.ident
            );
        }
        if !attributes_require_test(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if is_include(mac) {
            panic!(
                "{} uses nested production include!, which must be audited",
                self.source.display()
            );
        }
        visit::visit_macro(self, mac);
    }

    fn visit_stmt_macro(&mut self, mac: &'ast syn::StmtMacro) {
        if !attributes_require_test(&mac.attrs) {
            visit::visit_stmt_macro(self, mac);
        }
    }

    fn visit_expr_macro(&mut self, mac: &'ast syn::ExprMacro) {
        if !attributes_require_test(&mac.attrs) {
            visit::visit_expr_macro(self, mac);
        }
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if !attributes_require_test(&local.attrs) {
            visit::visit_local(self, local);
        }
    }
}

impl ModuleGraph {
    fn visit_file(&mut self, source: PathBuf) {
        let source = source
            .canonicalize()
            .unwrap_or_else(|error| panic!("resolve Rust module {}: {error}", source.display()));
        assert!(
            self.visited.insert(source.clone()),
            "production Rust module {} is reached more than once",
            source.display()
        );
        let text = std::fs::read_to_string(&source)
            .unwrap_or_else(|error| panic!("read Rust module {}: {error}", source.display()));
        let file = syn::parse_file(&text)
            .unwrap_or_else(|error| panic!("parse Rust module {}: {error}", source.display()));
        if attributes_require_test(&file.attrs) {
            return;
        }
        self.sources.push(source.clone());
        let module_dir = if matches!(
            source.file_name().and_then(|name| name.to_str()),
            Some("main.rs" | "lib.rs" | "mod.rs")
        ) {
            source.parent().expect("module parent").to_path_buf()
        } else {
            source.with_extension("")
        };
        self.visit_items(
            &file.items,
            &source,
            &module_dir,
            source.parent().expect("module parent"),
        );
    }

    fn visit_items(&mut self, items: &[Item], source: &Path, module_dir: &Path, path_base: &Path) {
        for item in items {
            if attributes_require_test(item_attributes(item)) {
                continue;
            }
            if let Item::Macro(item) = item {
                if is_include(&item.mac) {
                    panic!(
                        "{} uses production include!, which must be audited",
                        source.display()
                    );
                }
                assert!(
                    allowed_item_macro(&item.mac),
                    "{} uses an opaque production item macro `{}`",
                    source.display(),
                    path_key(&item.mac.path)
                );
            }
            let Item::Mod(module) = item else {
                UnsupportedNestedSource { source }.visit_item(item);
                continue;
            };
            reject_conditional_path(&module.attrs, source);
            let name = module.ident.unraw().to_string();
            if let Some((_, items)) = &module.content {
                let nested_dir = explicit_path(&module.attrs)
                    .map(|path| path_base.join(path))
                    .unwrap_or_else(|| module_dir.join(&name));
                self.visit_items(items, source, &nested_dir, &nested_dir);
                continue;
            }
            let resolved = if let Some(path) = explicit_path(&module.attrs) {
                path_base.join(path)
            } else {
                let flat = module_dir.join(format!("{name}.rs"));
                let nested = module_dir.join(&name).join("mod.rs");
                match (flat.exists(), nested.exists()) {
                    (true, false) => flat,
                    (false, true) => nested,
                    (true, true) => {
                        panic!("ambiguous Rust module `{name}` from {}", source.display())
                    }
                    (false, false) => {
                        panic!("unresolved Rust module `{name}` from {}", source.display())
                    }
                }
            };
            self.visit_file(resolved);
        }
    }
}

pub(super) fn rust_sources(root: &Path) -> Vec<PathBuf> {
    let mut graph = ModuleGraph {
        visited: HashSet::new(),
        sources: Vec::new(),
    };
    graph.visit_file(root.join("main.rs"));
    graph.sources.sort();
    graph.sources
}

pub(super) fn normalized_relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .expect("source below crate root")
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[test]
fn source_graph_follows_reachable_non_test_modules_regardless_of_filename() {
    let directory = tempfile::tempdir().expect("temporary module graph");
    let root = directory.path();
    for (path, source) in [
        (
            "main.rs",
            r#"
                mod live;
                #[path = "odd_tests.rs"] mod oddly_named;
                #[cfg(test)] mod fixture;
                #[cfg_attr(test, cfg(test))] mod cfg_attr_live;
                #[cfg_attr(not(test), cfg(test))] mod cfg_attr_test_only;
                #[cfg(any(test, all(feature = "x", not(feature = "x"))))] mod impossible;
                #[cfg(any(test, feature = "x"))] mod possible;
                #[cfg_attr(path, allow(dead_code))] mod predicate_named_path;
                #[cfg_attr(test, path = "odd_tests.rs")] mod inactive_conditional_path;
                #[r#path = "raw_path.rs"] mod raw_path;
                mod r#type;
                #[cfg(feature = "paired")]
                #[cfg_attr(not(feature = "paired"), path = "odd_tests.rs")]
                mod paired;
                mod inner_test;
                mod inline {
                    #[path = "renamed.rs"] mod child;
                }
                fn cfg_test_include() {
                    #[cfg(test)] include!("missing.rs");
                    #[cfg(test)] let _hidden = include!("missing_expr.rs");
                }
            "#,
        ),
        ("live.rs", "pub fn live() {}"),
        ("odd_tests.rs", "pub fn production() {}"),
        ("fixture.rs", "compile_error!(\"test only\");"),
        ("cfg_attr_live.rs", "pub fn production() {}"),
        ("cfg_attr_test_only.rs", "compile_error!(\"test only\");"),
        ("impossible.rs", "compile_error!(\"test only\");"),
        ("possible.rs", "pub fn production() {}"),
        ("predicate_named_path.rs", "pub fn production() {}"),
        ("inactive_conditional_path.rs", "pub fn production() {}"),
        ("raw_path.rs", "pub fn production() {}"),
        ("type.rs", "pub fn production() {}"),
        ("paired.rs", "pub fn production() {}"),
        (
            "inner_test.rs",
            "#![cfg(test)]\ncompile_error!(\"test only\");",
        ),
        ("inline/renamed.rs", "pub fn nested() {}"),
    ] {
        if let Some(parent) = root.join(path).parent() {
            std::fs::create_dir_all(parent).expect("create module fixture directory");
        }
        std::fs::write(root.join(path), source).expect("write module fixture");
    }
    let sources = rust_sources(root)
        .into_iter()
        .map(|path| normalized_relative(&path, &root.canonicalize().expect("canonical fixture")))
        .collect::<Vec<_>>();
    assert_eq!(
        sources,
        [
            "cfg_attr_live.rs",
            "inactive_conditional_path.rs",
            "inline/renamed.rs",
            "live.rs",
            "main.rs",
            "odd_tests.rs",
            "paired.rs",
            "possible.rs",
            "predicate_named_path.rs",
            "raw_path.rs",
            "type.rs",
        ]
    );
}

#[test]
fn source_graph_rejects_duplicate_paths_qualified_includes_and_conditional_paths() {
    for source in [
        "#[path = \"same.rs\"] mod one; #[path = \"same.rs\"] mod two;",
        "std::include!(\"same.rs\");",
        "r#include!(\"same.rs\");",
        "use std::include as inject; inject!(\"same.rs\");",
        "macro_rules! hidden { () => { mod hidden; } } hidden!();",
        "#[cfg_attr(feature = \"alternate\", path = \"same.rs\")] mod live;",
        "#[cfg_attr(feature = \"outer\", cfg_attr(feature = \"inner\", path = \"same.rs\"))] mod live;",
    ] {
        let directory = tempfile::tempdir().expect("temporary module graph");
        std::fs::write(directory.path().join("main.rs"), source).expect("write root module");
        std::fs::write(directory.path().join("same.rs"), "pub fn live() {}")
            .expect("write child module");
        assert!(
            std::panic::catch_unwind(|| rust_sources(directory.path())).is_err(),
            "unsupported production source topology must fail closed: {source}"
        );
    }
}
