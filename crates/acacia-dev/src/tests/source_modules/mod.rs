use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acacia_module_files::{
    aliases_include, hidden_wiring, included_file, is_ident, is_include, macro_attributes,
    DeclaredModule, ModuleContext,
};
use syn::ext::IdentExt;

// One `include!` literal (spliced) or `#[path]` literal, resolved in the
// module context rustc resolves it in.
#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Wiring {
    pub(super) file: PathBuf,
    pub(super) spliced: bool,
    pub(super) literal: String,
    pub(super) resolved: PathBuf,
}

// A unit test the module tree compiles outside every test-only module: a
// module only `cfg(test)` builds, or a test function.
#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct TestSite {
    pub(super) file: PathBuf,
    // Its path from the file's own module.
    pub(super) path: String,
    pub(super) kind: TestKind,
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum TestKind {
    InlineModule,
    // The file a test-only `mod name;` loads.
    FileModule(PathBuf),
    Function,
    // A macro whose tokens carry a test attribute or a test-only cfg, which
    // only its expansion places.
    Macro,
}

// Where a crate root places a file: its module path from that root.
#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Placement {
    pub(super) file: PathBuf,
    pub(super) root: PathBuf,
    pub(super) module: Vec<String>,
}

#[derive(Default)]
pub(super) struct ModuleTree {
    pub(super) wiring: BTreeSet<Wiring>,
    pub(super) tests: BTreeSet<TestSite>,
    pub(super) reached: BTreeSet<PathBuf>,
    pub(super) placements: BTreeSet<Placement>,
    pub(super) errors: BTreeSet<String>,
}

// Every workspace member target's crate root, relative to `root`.
pub(super) fn workspace_roots(root: &Path) -> Result<Vec<PathBuf>, String> {
    let metadata = crate::cargo_inventory::workspace_metadata(root)?;
    metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .flat_map(|package| &package.targets)
        .map(|target| {
            target
                .src_path
                .as_std_path()
                .strip_prefix(root)
                .map(Path::to_path_buf)
                .map_err(|_| format!("{} is outside the workspace", target.src_path))
        })
        .collect()
}

// Walks every module file the crate roots load, following `mod`, `#[path]`
// and `include!` the way rustc's expander does, with every cfg taken. A file
// two modules load is walked once for each, at each one's module path.
pub(super) fn walk(roots: &[PathBuf], read: impl Fn(&Path) -> Option<String>) -> ModuleTree {
    let mut tree = ModuleTree::default();
    let mut pending = roots
        .iter()
        .map(|root| Pending {
            file: root.clone(),
            context: ModuleContext::mod_rs(root),
            spliced: false,
            test_only: false,
            root: root.clone(),
            module: Vec::new(),
            loaders: Vec::new(),
        })
        .collect::<Vec<_>>();
    let mut walked = BTreeSet::new();
    while let Some(next) = pending.pop() {
        if next.loaders.contains(&next.file) {
            let chain = next
                .loaders
                .iter()
                .chain([&next.file])
                .map(|file| file.display().to_string())
                .collect::<Vec<_>>();
            tree.errors.insert(format!(
                "{} loads itself: {}",
                next.file.display(),
                chain.join(" -> ")
            ));
            continue;
        }
        if !walked.insert((
            next.file.clone(),
            next.context.clone(),
            next.test_only,
            next.root.clone(),
            next.module.clone(),
        )) {
            continue;
        }
        let Some(source) = read(&next.file) else {
            tree.errors
                .insert(format!("{}: cannot be read", next.file.display()));
            continue;
        };
        tree.reached.insert(next.file.clone());
        tree.placements.insert(Placement {
            file: next.file.clone(),
            root: next.root.clone(),
            module: next.module.clone(),
        });
        let mut walk = FileWalk {
            from: &next,
            contexts: vec![next.context.clone()],
            modules: Vec::new(),
            test_only: next.test_only,
            exists: &|path: &Path| read(path).is_some(),
            tree: &mut tree,
            pending: &mut pending,
        };
        match syn::parse_file(&source) {
            Ok(syntax) => syn::visit::Visit::visit_file(&mut walk, &syntax),
            // An include! in expression position splices an expression.
            Err(error) => match syn::parse_str::<syn::Expr>(&source) {
                Ok(expression) if next.spliced => {
                    syn::visit::Visit::visit_expr(&mut walk, &expression)
                }
                _ => walk.error(error.to_string()),
            },
        }
    }
    tree
}

// A file the walk has yet to read, with the context rustc reads it in.
struct Pending {
    file: PathBuf,
    context: ModuleContext,
    spliced: bool,
    // Whether only `cfg(test)` builds it.
    test_only: bool,
    // The crate root that reaches it, and its module path from there.
    root: PathBuf,
    module: Vec<String>,
    // The files that load it, from the root down.
    loaders: Vec<PathBuf>,
}

struct FileWalk<'a> {
    from: &'a Pending,
    contexts: Vec<ModuleContext>,
    // The inline modules from the file's own module down to the item.
    modules: Vec<String>,
    // Whether the walk is inside a test-only module.
    test_only: bool,
    exists: &'a dyn Fn(&Path) -> bool,
    tree: &'a mut ModuleTree,
    pending: &'a mut Vec<Pending>,
}

impl FileWalk<'_> {
    fn context(&self) -> &ModuleContext {
        self.contexts.last().expect("module context")
    }

    fn error(&mut self, message: String) {
        self.tree
            .errors
            .insert(format!("{}: {message}", self.from.file.display()));
    }

    fn record(&mut self, spliced: bool, literal: String, resolved: PathBuf) {
        self.tree.wiring.insert(Wiring {
            file: self.from.file.clone(),
            spliced,
            literal,
            resolved,
        });
    }

    // Records the test `name` unless a test-only module already holds it.
    fn record_test(&mut self, name: String, kind: TestKind) {
        if self.test_only {
            return;
        }
        let path = self
            .modules
            .iter()
            .cloned()
            .chain([name])
            .collect::<Vec<_>>()
            .join("::");
        self.tree.tests.insert(TestSite {
            file: self.from.file.clone(),
            path,
            kind,
        });
    }

    // Queues `file`, which the item at the walk's position loads: as the
    // module `name` there, or spliced into it when `name` is `None`.
    fn load(
        &mut self,
        file: PathBuf,
        context: ModuleContext,
        name: Option<&syn::Ident>,
        test_only: bool,
    ) {
        let mut module = self.from.module.clone();
        module.extend(self.modules.iter().cloned());
        module.extend(name.map(|name| name.unraw().to_string()));
        let mut loaders = self.from.loaders.clone();
        loaders.push(self.from.file.clone());
        self.pending.push(Pending {
            file,
            context,
            spliced: name.is_none(),
            test_only,
            root: self.from.root.clone(),
            module,
            loaders,
        });
    }
}

impl<'ast> syn::visit::Visit<'ast> for FileWalk<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        let declaration = match self.context().declare(item, self.exists) {
            Ok(declaration) => declaration,
            Err(message) => {
                self.error(message);
                return;
            }
        };
        if let Some((literal, resolved)) = declaration.path {
            self.record(false, literal, resolved);
        }
        let test_only = item.attrs.iter().any(requires_test);
        match declaration.module {
            DeclaredModule::Inline(context) => {
                if test_only {
                    self.record_test(item.ident.unraw().to_string(), TestKind::InlineModule);
                }
                let outer = self.test_only;
                self.test_only |= test_only;
                self.contexts.push(context);
                self.modules.push(item.ident.unraw().to_string());
                for item in &item.content.as_ref().expect("inline module").1 {
                    self.visit_item(item);
                }
                self.modules.pop();
                self.contexts.pop();
                self.test_only = outer;
            }
            DeclaredModule::File(file, context) => {
                if test_only {
                    self.record_test(
                        item.ident.unraw().to_string(),
                        TestKind::FileModule(file.clone()),
                    );
                }
                self.load(
                    file,
                    context,
                    Some(&item.ident),
                    self.test_only || test_only,
                );
            }
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if item.attrs.iter().any(is_test_attribute) {
            self.record_test(item.sig.ident.unraw().to_string(), TestKind::Function);
        }
        syn::visit::visit_item_fn(self, item);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if aliases_include(&item.tree) {
            self.error("renames include!, whose uses cannot be resolved".to_owned());
        }
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let context = self.context().block();
        self.contexts.push(context);
        syn::visit::visit_block(self, block);
        self.contexts.pop();
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Some((literal, resolved)) = included_file(&self.from.file, mac) {
            self.record(true, literal, resolved.clone());
            let context = ModuleContext::mod_rs(&resolved);
            self.load(resolved, context, None, self.test_only);
        } else if is_include(mac) {
            self.error("include! of a computed path cannot be resolved".to_owned());
        } else if let Some(hidden) = hidden_wiring(mac) {
            self.error(format!(
                "macro `{}!` wraps {hidden}, which cannot be resolved",
                macro_name(mac)
            ));
        }
        if carries_test(mac) {
            self.record_test(format!("{}!", macro_name(mac)), TestKind::Macro);
        }
        syn::visit::visit_macro(self, mac);
    }
}

fn macro_name(mac: &syn::Macro) -> String {
    mac.path
        .segments
        .last()
        .map_or(String::new(), |segment| segment.ident.unraw().to_string())
}

// `#[test]`, a test attribute such as `#[tokio::test]`, or one named like
// `#[wasm_bindgen_test]`.
pub(super) fn is_test_attribute(attribute: &syn::Attribute) -> bool {
    names_test(attribute.path())
}

fn names_test(path: &syn::Path) -> bool {
    path.segments.last().is_some_and(|segment| {
        let name = segment.ident.unraw().to_string();
        name == "test" || name.ends_with("_test")
    })
}

// Whether a `cfg` attribute holds only under `cfg(test)`.
pub(super) fn requires_test(attribute: &syn::Attribute) -> bool {
    cfg_requires_test(&attribute.meta)
}

fn cfg_requires_test(meta: &syn::Meta) -> bool {
    matches!(meta, syn::Meta::List(list) if is_ident(&list.path, "cfg")
        && list.parse_args::<syn::Meta>().is_ok_and(|meta| predicate_requires_test(&meta)))
}

// Whether a macro's tokens carry a test attribute or a cfg only test builds
// take.
pub(super) fn carries_test(mac: &syn::Macro) -> bool {
    macro_attributes(mac)
        .iter()
        .any(|meta| names_test(meta.path()) || cfg_requires_test(meta))
}

fn predicate_requires_test(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => is_ident(path, "test"),
        syn::Meta::List(list) => {
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            if is_ident(&list.path, "all") {
                nested.iter().any(predicate_requires_test)
            } else if is_ident(&list.path, "any") {
                !nested.is_empty() && nested.iter().all(predicate_requires_test)
            } else {
                false
            }
        }
        syn::Meta::NameValue(_) => false,
    }
}

fn walk_sources(sources: &[(&str, &str)]) -> ModuleTree {
    walk_roots(&["c/src/lib.rs"], sources)
}

fn walk_roots(roots: &[&str], sources: &[(&str, &str)]) -> ModuleTree {
    let sources = sources
        .iter()
        .map(|(path, source)| (PathBuf::from(path), source.to_string()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let roots = roots.iter().map(PathBuf::from).collect::<Vec<_>>();
    walk(&roots, |path| sources.get(path).cloned())
}

fn resolved_paths(tree: &ModuleTree) -> Vec<String> {
    let mut paths = tree
        .wiring
        .iter()
        .map(|wiring| format!("{} -> {}", wiring.file.display(), wiring.resolved.display()))
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

#[test]
fn path_inside_an_inline_module_resolves_below_its_module_directories() {
    let tree = walk_sources(&[
        (
            "c/src/lib.rs",
            "mod outer { #[path = \"p.rs\"] mod inner; } mod a; mod b; \
             #[path = \"loaded.rs\"] mod loaded;",
        ),
        ("c/src/outer/p.rs", ""),
        ("c/src/a.rs", "mod inline { #[path = \"q.rs\"] mod inner; }"),
        ("c/src/a/inline/q.rs", ""),
        (
            "c/src/b/mod.rs",
            "mod inline { #[path = \"r.rs\"] mod inner; }",
        ),
        ("c/src/b/inline/r.rs", ""),
        (
            "c/src/loaded.rs",
            "mod inline { #[path = \"s.rs\"] mod inner; }",
        ),
        ("c/src/inline/s.rs", ""),
    ]);
    assert_eq!(tree.errors, BTreeSet::new());
    assert_eq!(
        resolved_paths(&tree),
        [
            "c/src/a.rs -> c/src/a/inline/q.rs",
            "c/src/b/mod.rs -> c/src/b/inline/r.rs",
            "c/src/lib.rs -> c/src/loaded.rs",
            "c/src/lib.rs -> c/src/outer/p.rs",
            "c/src/loaded.rs -> c/src/inline/s.rs",
        ]
    );
    assert_eq!(tree.reached.len(), 8);
}

#[test]
fn path_on_an_inline_module_names_its_directory() {
    let tree = walk_sources(&[
        (
            "c/src/lib.rs",
            "#[path = \"d\"] mod m { mod n; #[path = \"x.rs\"] mod x; } mod a; \
             include!(\"inc/part.rs\"); \
             fn f() { #[path = \"t.rs\"] mod t; mod inline { #[path = \"u.rs\"] mod u; } }",
        ),
        ("c/src/d/n.rs", ""),
        ("c/src/d/x.rs", ""),
        (
            "c/src/a.rs",
            "#[path = \"e\"] mod m { mod n; } fn g() { #[path = \"v.rs\"] mod v; }",
        ),
        ("c/src/e/n.rs", ""),
        ("c/src/v.rs", ""),
        ("c/src/inc/part.rs", "mod sub;"),
        ("c/src/inc/sub.rs", ""),
        ("c/src/t.rs", ""),
        ("c/src/inline/u.rs", ""),
    ]);
    assert_eq!(tree.errors, BTreeSet::new());
    assert_eq!(
        resolved_paths(&tree),
        [
            "c/src/a.rs -> c/src/e",
            "c/src/a.rs -> c/src/v.rs",
            "c/src/lib.rs -> c/src/d",
            "c/src/lib.rs -> c/src/d/x.rs",
            "c/src/lib.rs -> c/src/inc/part.rs",
            "c/src/lib.rs -> c/src/inline/u.rs",
            "c/src/lib.rs -> c/src/t.rs",
        ]
    );
    assert_eq!(tree.reached.len(), 10);
}

#[test]
fn wiring_the_walk_cannot_place_fails_closed() {
    let tree = walk_sources(&[(
        "c/src/lib.rs",
        "#[cfg_attr(test, path = \"x.rs\")] mod a; fn f() { mod b; } mod missing; \
         macro_rules! declare { ($name:ident) => { mod $name; }; } \
         wrapped! { #[path = \"y.rs\"] mod y; } #[path = \"lib.rs\"] mod again; \
         use std::{include as inject, vec}; include!(concat!(\"a\", \".rs\"));",
    )]);
    let errors = tree.errors.iter().cloned().collect::<Vec<_>>().join("\n");
    for expected in [
        "`mod a` takes its path from cfg_attr, which cannot be resolved",
        "`mod b;` inside a block loads no file without #[path]",
        "`mod missing;` resolves to neither of c/src/missing.rs and c/src/missing/mod.rs",
        "macro `macro_rules!` wraps an out-of-line module",
        "macro `wrapped!` wraps a #[path] attribute",
        "c/src/lib.rs loads itself: c/src/lib.rs -> c/src/lib.rs",
        "c/src/lib.rs: renames include!, whose uses cannot be resolved",
        "c/src/lib.rs: include! of a computed path cannot be resolved",
    ] {
        assert!(
            errors.contains(expected),
            "{expected} missing from:\n{errors}"
        );
    }
    assert_eq!(tree.errors.len(), 8, "{errors}");
}

#[test]
fn unit_tests_are_recorded_outside_test_only_modules_only() {
    let tree = walk_sources(&[
        (
            "c/src/lib.rs",
            "#[cfg(test)] mod tests { #[test] fn inner() {} mod deeper { #[test] fn d() {} } } \
             mod plain { #[test] fn bare() {} #[cfg(all(test, unix))] mod unix_tests; } \
             #[cfg(any(test, feature = \"x\"))] mod maybe { #[test] fn m() {} } \
             #[cfg(test)] #[path = \"tests/mod.rs\"] mod wired; \
             #[r#cfg(r#all(r#test, unix))] mod raw_tests { #[r#test] fn r() {} } \
             #[cfg(test)] mod flat; \
             cases! { #[test] fn generated() {} } \
             macro_rules! make { () => { #[cfg(all(test, unix))] mod made {} }; } \
             quote! { #[cfg(any(feature = \"authoring\", test))] fn f() {} } \
             #[cfg(test)] mod hidden { cases! { #[test] fn h() {} } }",
        ),
        ("c/src/plain/unix_tests.rs", "#[test] fn hidden() {}"),
        (
            "c/src/tests/mod.rs",
            "#[test] fn wired() {} include!(\"more.rs\");",
        ),
        ("c/src/tests/more.rs", "#[tokio::test] async fn more() {}"),
        ("c/src/flat.rs", "#[test] fn flat() {}"),
    ]);
    assert_eq!(tree.errors, BTreeSet::new());
    let sites = tree
        .tests
        .iter()
        .map(|site| format!("{} {} {:?}", site.file.display(), site.path, site.kind))
        .collect::<Vec<_>>();
    assert_eq!(
        sites,
        [
            "c/src/lib.rs cases! Macro",
            "c/src/lib.rs flat FileModule(\"c/src/flat.rs\")",
            "c/src/lib.rs hidden InlineModule",
            "c/src/lib.rs macro_rules! Macro",
            "c/src/lib.rs maybe::m Function",
            "c/src/lib.rs plain::bare Function",
            "c/src/lib.rs plain::unix_tests FileModule(\"c/src/plain/unix_tests.rs\")",
            "c/src/lib.rs raw_tests InlineModule",
            "c/src/lib.rs tests InlineModule",
            "c/src/lib.rs wired FileModule(\"c/src/tests/mod.rs\")",
        ]
    );
    assert_eq!(tree.reached.len(), 5);
}

#[test]
fn each_root_places_a_file_at_the_module_path_it_reaches_it_by() {
    let tree = walk_roots(
        &["c/src/lib.rs", "c/src/main.rs"],
        &[
            (
                "c/src/lib.rs",
                "mod a; #[path = \"a.rs\"] mod again; mod inline { include!(\"inc.rs\"); }",
            ),
            // `mod a;` makes a.rs a non-mod-rs file and `#[path]` a mod-rs
            // one, so its `mod b;` loads a different file through each.
            ("c/src/a.rs", "mod b;"),
            ("c/src/a/b.rs", ""),
            ("c/src/b.rs", ""),
            ("c/src/inc.rs", ""),
            ("c/src/main.rs", "#[path = \"a.rs\"] mod shared;"),
        ],
    );
    assert_eq!(tree.errors, BTreeSet::new());
    let mut placements = tree
        .placements
        .iter()
        .map(|placement| {
            format!(
                "{} {} {}",
                placement.file.display(),
                placement.root.display(),
                placement.module.join("::")
            )
        })
        .collect::<Vec<_>>();
    placements.sort();
    assert_eq!(
        placements,
        [
            "c/src/a.rs c/src/lib.rs a",
            "c/src/a.rs c/src/lib.rs again",
            "c/src/a.rs c/src/main.rs shared",
            "c/src/a/b.rs c/src/lib.rs a::b",
            "c/src/b.rs c/src/lib.rs again::b",
            "c/src/b.rs c/src/main.rs shared::b",
            "c/src/inc.rs c/src/lib.rs inline",
            "c/src/lib.rs c/src/lib.rs ",
            "c/src/main.rs c/src/main.rs ",
        ]
    );
}
