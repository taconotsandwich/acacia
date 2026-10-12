use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use acacia_module_files::{hidden_wiring, included_file, DeclaredModule, ModuleContext};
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

fn is_include(mac: &syn::Macro) -> bool {
    mac.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident.unraw() == "include")
}

/// Item macros whose expansion loads no source file: the generated Slint
/// modules, and `macro_rules` definitions, whose bodies `hidden_wiring`
/// checks.
fn allowed_item_macro(mac: &syn::Macro) -> bool {
    matches!(
        path_key(&mac.path).as_str(),
        "slint::include_modules" | "macro_rules"
    )
}

fn use_tree_aliases_include(tree: &syn::UseTree) -> bool {
    match tree {
        syn::UseTree::Path(path) => use_tree_aliases_include(&path.tree),
        syn::UseTree::Rename(rename) => rename.ident.unraw() == "include",
        syn::UseTree::Group(group) => group.items.iter().any(use_tree_aliases_include),
        syn::UseTree::Name(_) | syn::UseTree::Glob(_) => false,
    }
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

/// A file a production item loads: its path, the context its items resolve
/// in, and whether an `include!` splices it, in which case it may hold an
/// expression rather than items.
type Load = (PathBuf, ModuleContext, bool);

/// The walk of one file's production items, tracking the module and block
/// contexts rustc resolves `mod`, `#[path]` and `include!` in.
struct FileWalk<'a> {
    source: &'a Path,
    contexts: Vec<ModuleContext>,
    loads: Vec<Load>,
}

impl FileWalk<'_> {
    fn context(&self) -> &ModuleContext {
        self.contexts.last().expect("a module context")
    }
}

impl<'ast> Visit<'ast> for FileWalk<'_> {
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
                is_include(&item.mac) || allowed_item_macro(&item.mac),
                "{} uses an opaque production item macro `{}`",
                self.source.display(),
                path_key(&item.mac.path)
            );
        }
        visit::visit_item(self, item);
    }

    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        let declaration = self
            .context()
            .declare(module, Path::is_file)
            .unwrap_or_else(|error| panic!("{}: {error}", self.source.display()));
        match declaration.module {
            DeclaredModule::Inline(context) => {
                self.contexts.push(context);
                visit::visit_item_mod(self, module);
                self.contexts.pop();
            }
            DeclaredModule::File(file, context) => self.loads.push((file, context, false)),
        }
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.contexts.push(self.context().block());
        visit::visit_block(self, block);
        self.contexts.pop();
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Some((_, file)) = included_file(self.source, mac) {
            let context = ModuleContext::mod_rs(&file);
            self.loads.push((file, context, true));
            return;
        }
        assert!(
            !is_include(mac),
            "{} uses an include! of a computed path, which production source discovery cannot follow",
            self.source.display()
        );
        if let Some(wiring) = hidden_wiring(mac) {
            panic!(
                "{} hides {wiring} inside `{}!`, which production source discovery cannot follow",
                self.source.display(),
                path_key(&mac.path)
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

/// Every file a non-test build of the binary at `root/main.rs` compiles.
pub(super) fn rust_sources(root: &Path) -> Vec<PathBuf> {
    let main = root
        .join("main.rs")
        .canonicalize()
        .unwrap_or_else(|error| panic!("resolve {}/main.rs: {error}", root.display()));
    let mut visited = HashSet::new();
    let mut sources = Vec::new();
    let mut pending = vec![(main.clone(), ModuleContext::mod_rs(&main), false)];
    while let Some((source, context, spliced)) = pending.pop() {
        let source = source
            .canonicalize()
            .unwrap_or_else(|error| panic!("resolve Rust module {}: {error}", source.display()));
        assert!(
            visited.insert(source.clone()),
            "production Rust module {} is reached more than once",
            source.display()
        );
        let text = std::fs::read_to_string(&source)
            .unwrap_or_else(|error| panic!("read Rust module {}: {error}", source.display()));
        let mut walk = FileWalk {
            source: &source,
            contexts: vec![context],
            loads: Vec::new(),
        };
        match syn::parse_file(&text) {
            Ok(file) if attributes_require_test(&file.attrs) => continue,
            Ok(file) => walk.visit_file(&file),
            Err(_) if spliced => walk.visit_expr(
                &syn::parse_str(&text)
                    .unwrap_or_else(|error| panic!("parse {}: {error}", source.display())),
            ),
            Err(error) => panic!("parse Rust module {}: {error}", source.display()),
        }
        pending.extend(walk.loads);
        sources.push(source);
    }
    sources.sort();
    sources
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
                #[cfg(test)] #[cfg_attr(test, path = "fixture.rs")] mod test_only_path;
                #[r#path = "raw_named.rs"] mod raw_path;
                mod r#type;
                mod inner_test;
                mod inline {
                    #[path = "renamed.rs"] mod child;
                }
                std::include!("spliced/items.rs");
                const TABLE: [u8; 2] = r#include!("table.rs");
                fn block() {
                    #[path = "block_path.rs"] mod block_path;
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
        ("raw_named.rs", "pub fn production() {}"),
        ("type.rs", "pub fn production() {}"),
        (
            "inner_test.rs",
            "#![cfg(test)]\ncompile_error!(\"test only\");",
        ),
        ("inline/renamed.rs", "pub fn nested() {}"),
        // An included file's `mod` items resolve against its own directory.
        ("spliced/items.rs", "mod deeper;"),
        ("spliced/deeper.rs", "pub fn deeper() {}"),
        ("table.rs", "[1, 2]"),
        ("block_path.rs", "pub fn in_block() {}"),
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
            "block_path.rs",
            "cfg_attr_live.rs",
            "inline/renamed.rs",
            "live.rs",
            "main.rs",
            "odd_tests.rs",
            "possible.rs",
            "predicate_named_path.rs",
            "raw_named.rs",
            "spliced/deeper.rs",
            "spliced/items.rs",
            "table.rs",
            "type.rs",
        ]
    );
}

#[test]
fn source_graph_fails_closed_on_wiring_it_cannot_resolve() {
    for (source, expected) in [
        (
            "#[path = \"same.rs\"] mod one; #[path = \"same.rs\"] mod two;",
            "is reached more than once",
        ),
        (
            "use std::include as inject; inject!(\"same.rs\");",
            "aliases include!",
        ),
        (
            "include!(concat!(\"same\", \".rs\"));",
            "include! of a computed path",
        ),
        (
            "macro_rules! hidden { () => { mod hidden; } } hidden!();",
            "hides an out-of-line module inside `macro_rules!`",
        ),
        (
            "fn f() { wrapped!(#[path = \"same.rs\"] mod m;); }",
            "hides a #[path] attribute inside `wrapped!`",
        ),
        (
            "wrapped! { fn f() {} }",
            "opaque production item macro `wrapped`",
        ),
        (
            "fn f() { mod same; }",
            "`mod same;` inside a block loads no file without #[path]",
        ),
        (
            "#[cfg_attr(feature = \"alternate\", path = \"same.rs\")] mod live;",
            "takes its path from cfg_attr",
        ),
        (
            "#[cfg_attr(test, path = \"same.rs\")] mod live;",
            "takes its path from cfg_attr",
        ),
        (
            "#[cfg(feature = \"paired\")] \
             #[cfg_attr(not(feature = \"paired\"), path = \"same.rs\")] mod live;",
            "takes its path from cfg_attr",
        ),
        (
            "#[cfg_attr(feature = \"outer\", cfg_attr(feature = \"inner\", path = \"same.rs\"))] mod live;",
            "takes its path from cfg_attr",
        ),
    ] {
        let directory = tempfile::tempdir().expect("temporary module graph");
        std::fs::write(directory.path().join("main.rs"), source).expect("write root module");
        for child in ["same.rs", "live.rs"] {
            std::fs::write(directory.path().join(child), "pub fn live() {}")
                .expect("write child module");
        }
        let panic = std::panic::catch_unwind(|| rust_sources(directory.path()))
            .expect_err("unsupported production source topology must fail closed");
        let message = panic
            .downcast_ref::<String>()
            .expect("a formatted panic message");
        assert!(message.contains(expected), "{source}: {message}");
    }
}
