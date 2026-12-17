use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_dev_support::WorkspaceMetadataError;
use acacia_module_files::{
    DeclaredModule, ModuleContext, aliases_include, hidden_wiring, included_file, is_ident, is_include,
    macro_attributes,
};
use syn::ext::IdentExt;

#[derive(Debug)]
pub enum SourceModulesError {
    WorkspaceMetadata(WorkspaceMetadataError),
    TargetOutsideWorkspace { path: PathBuf },
}

impl fmt::Display for SourceModulesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::TargetOutsideWorkspace { path } => write!(f, "{} is outside the workspace", path.display()),
        }
    }
}

impl std::error::Error for SourceModulesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceMetadata(error) => Some(error),
            Self::TargetOutsideWorkspace { .. } => None,
        }
    }
}

impl From<WorkspaceMetadataError> for SourceModulesError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}

// One `include!` literal (spliced) or `#[path]` literal, resolved in the
// module context rustc resolves it in.
#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Wiring {
    pub file: PathBuf,
    pub spliced: bool,
    pub literal: String,
    pub resolved: PathBuf,
}

// A unit test the module tree compiles outside every test-only module: a
// module only `cfg(test)` builds, or a test function.
#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TestSite {
    pub file: PathBuf,
    // Its path from the file's own module.
    pub path: String,
    pub kind: TestKind,
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TestKind {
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
pub struct Placement {
    pub file: PathBuf,
    pub root: PathBuf,
    pub module: Vec<String>,
    // Whether only `cfg(test)` builds compile it there.
    pub test_only: bool,
}

#[derive(Default)]
pub struct ModuleTree {
    pub wiring: BTreeSet<Wiring>,
    pub tests: BTreeSet<TestSite>,
    pub reached: BTreeSet<PathBuf>,
    pub placements: BTreeSet<Placement>,
    pub errors: BTreeSet<String>,
}

impl ModuleTree {
    fn merge(&mut self, other: Self) {
        self.wiring.extend(other.wiring);
        self.tests.extend(other.tests);
        self.reached.extend(other.reached);
        self.placements.extend(other.placements);
        self.errors.extend(other.errors);
    }
}

/// The module tree of every workspace member target, read from `root`.
pub fn workspace_tree(root: &Path) -> Result<ModuleTree, SourceModulesError> {
    let roots = workspace_roots(root)?;
    Ok(walk(&roots, |path| std::fs::read_to_string(root.join(path)).ok()))
}

// Every workspace member target's crate root, relative to `root`.
pub fn workspace_roots(root: &Path) -> Result<Vec<PathBuf>, SourceModulesError> {
    let metadata = acacia_dev_support::workspace_metadata(root)?;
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
                .map_err(|_| SourceModulesError::TargetOutsideWorkspace {
                    path: target.src_path.as_std_path().to_path_buf(),
                })
        })
        .collect()
}

// Walks every module file the crate roots load, following `mod`, `#[path]`
// and `include!` the way rustc's expander does, with every cfg taken. A file
// two modules load is walked once for each, at each one's module path.
pub fn walk(roots: &[PathBuf], read: impl Fn(&Path) -> Option<String> + Sync) -> ModuleTree {
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(roots.len());
    if threads <= 1 {
        return walk_serial(roots, read);
    }
    // Parsing dominates the walk, and each root can be walked independently.
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let workers = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut tree = ModuleTree::default();
                    while let Some(root) = roots.get(next.fetch_add(1, Ordering::Relaxed)) {
                        tree.merge(walk_serial(std::slice::from_ref(root), &read));
                    }
                    tree
                })
            })
            .collect::<Vec<_>>();
        let mut tree = ModuleTree::default();
        for worker in workers {
            tree.merge(worker.join().expect("module walk thread panicked"));
        }
        tree
    })
}

fn walk_serial(roots: &[PathBuf], read: impl Fn(&Path) -> Option<String>) -> ModuleTree {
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
            tree.errors
                .insert(format!("{} loads itself: {}", next.file.display(), chain.join(" -> ")));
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
            tree.errors.insert(format!("{}: cannot be read", next.file.display()));
            continue;
        };
        tree.reached.insert(next.file.clone());
        tree.placements.insert(Placement {
            file: next.file.clone(),
            root: next.root.clone(),
            module: next.module.clone(),
            test_only: next.test_only,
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
                Ok(expression) if next.spliced => syn::visit::Visit::visit_expr(&mut walk, &expression),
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
    fn load(&mut self, file: PathBuf, context: ModuleContext, name: Option<&syn::Ident>, test_only: bool) {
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
            Err(error) => {
                self.error(error.to_string());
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
                    self.record_test(item.ident.unraw().to_string(), TestKind::FileModule(file.clone()));
                }
                self.load(file, context, Some(&item.ident), self.test_only || test_only);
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
pub fn is_test_attribute(attribute: &syn::Attribute) -> bool {
    names_test(attribute.path())
}

fn names_test(path: &syn::Path) -> bool {
    path.segments.last().is_some_and(|segment| {
        let name = segment.ident.unraw().to_string();
        name == "test" || name.ends_with("_test")
    })
}

// Whether a `cfg` attribute holds only under `cfg(test)`.
pub fn requires_test(attribute: &syn::Attribute) -> bool {
    cfg_requires_test(&attribute.meta)
}

fn cfg_requires_test(meta: &syn::Meta) -> bool {
    matches!(meta, syn::Meta::List(list) if is_ident(&list.path, "cfg")
        && list.parse_args::<syn::Meta>().is_ok_and(|meta| predicate_requires_test(&meta)))
}

// Whether a macro's tokens carry a test attribute or a cfg only test builds
// take.
pub fn carries_test(mac: &syn::Macro) -> bool {
    macro_attributes(mac)
        .iter()
        .any(|meta| names_test(meta.path()) || cfg_requires_test(meta))
}

fn predicate_requires_test(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => is_ident(path, "test"),
        syn::Meta::List(list) => {
            let Ok(nested) =
                list.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
            else {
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

#[cfg(test)]
#[path = "tests/source_modules/mod.rs"]
mod tests;
