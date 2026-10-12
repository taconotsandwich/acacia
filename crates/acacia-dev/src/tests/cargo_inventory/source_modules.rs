use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use syn::ext::IdentExt;

use super::module_files::{hidden_wiring, included_file, DeclaredModule, ModuleContext};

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
}

#[derive(Default)]
pub(super) struct ModuleTree {
    pub(super) wiring: BTreeSet<Wiring>,
    pub(super) tests: BTreeSet<TestSite>,
    pub(super) reached: BTreeSet<PathBuf>,
    pub(super) errors: Vec<String>,
}

// Walks every module file the crate roots load, following `mod`, `#[path]`
// and `include!` the way rustc's expander does, with every cfg taken.
pub(super) fn walk(roots: &[PathBuf], read: impl Fn(&Path) -> Option<String>) -> ModuleTree {
    let mut tree = ModuleTree::default();
    let mut pending = roots
        .iter()
        .map(|root| Pending {
            file: root.clone(),
            context: ModuleContext::mod_rs(root),
            spliced: false,
            test_only: false,
        })
        .collect::<Vec<_>>();
    let mut walked = BTreeSet::new();
    while let Some(Pending {
        file,
        context,
        spliced,
        test_only,
    }) = pending.pop()
    {
        if !walked.insert((file.clone(), context.clone(), test_only)) {
            continue;
        }
        let Some(source) = read(&file) else {
            tree.errors
                .push(format!("{}: cannot be read", file.display()));
            continue;
        };
        tree.reached.insert(file.clone());
        let mut walk = FileWalk {
            file: &file,
            contexts: vec![context],
            modules: Vec::new(),
            test_only,
            exists: &|path: &Path| read(path).is_some(),
            tree: &mut tree,
            pending: &mut pending,
        };
        match syn::parse_file(&source) {
            Ok(syntax) => syn::visit::Visit::visit_file(&mut walk, &syntax),
            // An include! in expression position splices an expression.
            Err(error) => match syn::parse_str::<syn::Expr>(&source) {
                Ok(expression) if spliced => syn::visit::Visit::visit_expr(&mut walk, &expression),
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
}

struct FileWalk<'a> {
    file: &'a Path,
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
            .push(format!("{}: {message}", self.file.display()));
    }

    fn record(&mut self, spliced: bool, literal: String, resolved: PathBuf) {
        self.tree.wiring.insert(Wiring {
            file: self.file.to_path_buf(),
            spliced,
            literal,
            resolved,
        });
    }

    // Records the test `name` unless a test-only module already holds it.
    fn record_test(&mut self, name: &syn::Ident, kind: TestKind) {
        if self.test_only {
            return;
        }
        let path = self
            .modules
            .iter()
            .cloned()
            .chain([name.unraw().to_string()])
            .collect::<Vec<_>>()
            .join("::");
        self.tree.tests.insert(TestSite {
            file: self.file.to_path_buf(),
            path,
            kind,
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
                    self.record_test(&item.ident, TestKind::InlineModule);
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
                    self.record_test(&item.ident, TestKind::FileModule(file.clone()));
                }
                self.pending.push(Pending {
                    file,
                    context,
                    spliced: false,
                    test_only: self.test_only || test_only,
                });
            }
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if item.attrs.iter().any(is_test_attribute) {
            self.record_test(&item.sig.ident, TestKind::Function);
        }
        syn::visit::visit_item_fn(self, item);
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let context = self.context().block();
        self.contexts.push(context);
        syn::visit::visit_block(self, block);
        self.contexts.pop();
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Some((literal, resolved)) = included_file(self.file, mac) {
            self.record(true, literal, resolved.clone());
            let context = ModuleContext::mod_rs(&resolved);
            self.pending.push(Pending {
                file: resolved,
                context,
                spliced: true,
                test_only: self.test_only,
            });
        } else if let Some(hidden) = hidden_wiring(mac) {
            let name = mac.path.segments.last().map(|segment| &segment.ident);
            self.error(format!(
                "macro `{}!` wraps {hidden}, which cannot be resolved",
                name.map_or(String::new(), ToString::to_string)
            ));
        }
        syn::visit::visit_macro(self, mac);
    }
}

// `#[test]`, a test attribute such as `#[tokio::test]`, or one named like
// `#[wasm_bindgen_test]`.
pub(super) fn is_test_attribute(attribute: &syn::Attribute) -> bool {
    attribute.path().segments.last().is_some_and(|segment| {
        let name = segment.ident.unraw().to_string();
        name == "test" || name.ends_with("_test")
    })
}

// Whether a `cfg` attribute holds only under `cfg(test)`.
pub(super) fn requires_test(attribute: &syn::Attribute) -> bool {
    attribute.path().is_ident("cfg")
        && attribute
            .parse_args::<syn::Meta>()
            .is_ok_and(|meta| predicate_requires_test(&meta))
}

fn predicate_requires_test(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::List(list) => {
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            if list.path.is_ident("all") {
                nested.iter().any(predicate_requires_test)
            } else if list.path.is_ident("any") {
                !nested.is_empty() && nested.iter().all(predicate_requires_test)
            } else {
                false
            }
        }
        syn::Meta::NameValue(_) => false,
    }
}

fn walk_sources(sources: &[(&str, &str)]) -> ModuleTree {
    let sources = sources
        .iter()
        .map(|(path, source)| (PathBuf::from(path), source.to_string()))
        .collect::<std::collections::BTreeMap<_, _>>();
    walk(&[PathBuf::from("c/src/lib.rs")], |path| {
        sources.get(path).cloned()
    })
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
    assert_eq!(tree.errors, Vec::<String>::new());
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
    assert_eq!(tree.errors, Vec::<String>::new());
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
         wrapped! { #[path = \"y.rs\"] mod y; }",
    )]);
    let errors = tree.errors.join("\n");
    for expected in [
        "`mod a` takes its path from cfg_attr, which cannot be resolved",
        "`mod b;` inside a block loads no file without #[path]",
        "`mod missing;` resolves to neither of c/src/missing.rs and c/src/missing/mod.rs",
        "macro `macro_rules!` wraps an out-of-line module",
        "macro `wrapped!` wraps a #[path] attribute",
    ] {
        assert!(
            errors.contains(expected),
            "{expected} missing from:\n{errors}"
        );
    }
    assert_eq!(tree.errors.len(), 5, "{errors}");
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
             #[cfg(test)] mod flat;",
        ),
        ("c/src/plain/unix_tests.rs", "#[test] fn hidden() {}"),
        (
            "c/src/tests/mod.rs",
            "#[test] fn wired() {} include!(\"more.rs\");",
        ),
        ("c/src/tests/more.rs", "#[tokio::test] async fn more() {}"),
        ("c/src/flat.rs", "#[test] fn flat() {}"),
    ]);
    assert_eq!(tree.errors, Vec::<String>::new());
    let sites = tree
        .tests
        .iter()
        .map(|site| format!("{} {} {:?}", site.file.display(), site.path, site.kind))
        .collect::<Vec<_>>();
    assert_eq!(
        sites,
        [
            "c/src/lib.rs flat FileModule(\"c/src/flat.rs\")",
            "c/src/lib.rs maybe::m Function",
            "c/src/lib.rs plain::bare Function",
            "c/src/lib.rs plain::unix_tests FileModule(\"c/src/plain/unix_tests.rs\")",
            "c/src/lib.rs tests InlineModule",
            "c/src/lib.rs wired FileModule(\"c/src/tests/mod.rs\")",
        ]
    );
    assert_eq!(tree.reached.len(), 5);
}
