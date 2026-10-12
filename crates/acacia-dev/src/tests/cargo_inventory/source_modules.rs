use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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

#[derive(Default)]
pub(super) struct ModuleTree {
    pub(super) wiring: BTreeSet<Wiring>,
    pub(super) reached: BTreeSet<PathBuf>,
    pub(super) errors: Vec<String>,
}

// Walks every module file the crate roots load, following `mod`, `#[path]`
// and `include!` the way rustc's expander does, with every cfg taken.
pub(super) fn walk(roots: &[PathBuf], read: impl Fn(&Path) -> Option<String>) -> ModuleTree {
    let mut tree = ModuleTree::default();
    let mut pending = roots
        .iter()
        .map(|root| (root.clone(), ModuleContext::mod_rs(root), false))
        .collect::<Vec<_>>();
    let mut walked = BTreeSet::new();
    while let Some((file, context, spliced)) = pending.pop() {
        if !walked.insert((file.clone(), context.clone())) {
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

struct FileWalk<'a> {
    file: &'a Path,
    contexts: Vec<ModuleContext>,
    exists: &'a dyn Fn(&Path) -> bool,
    tree: &'a mut ModuleTree,
    pending: &'a mut Vec<(PathBuf, ModuleContext, bool)>,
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
        match declaration.module {
            DeclaredModule::Inline(context) => {
                self.contexts.push(context);
                for item in &item.content.as_ref().expect("inline module").1 {
                    self.visit_item(item);
                }
                self.contexts.pop();
            }
            DeclaredModule::File(file, context) => self.pending.push((file, context, false)),
        }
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
            self.pending.push((resolved, context, true));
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
