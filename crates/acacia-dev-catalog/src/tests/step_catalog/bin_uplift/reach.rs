//! The sites a run of a compiled target reaches: those among the items its
//! tests or its `main` can call.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use super::filters::test_name;
use super::program::{Compiler, Features, Id};
use super::sites::{self, Site};
use super::source::{Ignored, Kind};
use super::workspace::Workspace;

/// A run: its crate, entries, dispatch words and compiler test context.
type Run = (usize, Vec<Id>, Vec<String>, Compiler);
type ItemSites = BTreeMap<Id, BTreeSet<Site>>;
type SiteContext = (Vec<String>, Option<usize>, Option<Features>);

pub(super) struct Analysis {
    pub(super) workspace: Workspace,
    /// Item sites for the same dispatch context used by reachability. The
    /// empty context retains the conservative union of every match arm.
    sites: RefCell<BTreeMap<SiteContext, ItemSites>>,
    /// The sites each run reaches, by crate, entries and the words that
    /// choose arms, once found.
    reached: RefCell<BTreeMap<Run, BTreeSet<Site>>>,
}

/// Which compiled target of a package.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Target<'a> {
    Library,
    Binary(&'a str),
    Example(&'a str),
    /// An integration test, custom harness or benchmark.
    Test(&'a str),
}

impl Analysis {
    pub(super) fn new(workspace: Workspace) -> Analysis {
        Analysis {
            workspace,
            sites: RefCell::default(),
            reached: RefCell::default(),
        }
    }

    /// The crate a package's target compiles to.
    pub(super) fn krate(&self, package: &str, target: Target<'_>) -> Option<usize> {
        self.workspace.program.crates.iter().position(|krate| {
            let kinds = krate.kind.split('+').collect::<Vec<_>>();
            krate.package == package
                && match target {
                    Target::Library => !kinds
                        .iter()
                        .any(|kind| matches!(*kind, "bin" | "test" | "bench" | "example")),
                    Target::Binary(name) => krate.target == name && kinds.contains(&"bin"),
                    Target::Example(name) => krate.target == name && kinds.contains(&"example"),
                    Target::Test(name) => {
                        krate.target == name
                            && kinds.iter().any(|kind| matches!(*kind, "test" | "bench"))
                    }
                }
        })
    }

    /// The crate of the package that owns `bin`, compiled as that bin.
    pub(super) fn bin(&self, bin: &str) -> Option<usize> {
        let package = self.workspace.bins.get(bin)?;
        self.krate(package, Target::Binary(bin))
    }

    fn reached(
        &self,
        krate: usize,
        entries: Vec<Id>,
        words: &[String],
        compiler: Compiler,
    ) -> BTreeSet<Site> {
        let program = &self.workspace.program;
        let key = (krate, entries, program.dispatching(words), compiler);
        if let Some(found) = self.reached.borrow().get(&key) {
            return found.clone();
        }
        let mut contexts = self.sites.borrow_mut();
        let sites = contexts
            .entry((
                key.2.clone(),
                key.3.test.then_some(krate),
                key.3.features.clone(),
            ))
            .or_insert_with(|| {
                sites::sites(
                    &self.workspace,
                    &key.2,
                    key.3.test.then_some(krate),
                    key.3.features.as_ref(),
                )
            });
        let links = program.compiler_links(krate, key.3.features.as_ref());
        let found = program
            .reach(
                key.1.iter().copied(),
                &key.2,
                &links,
                key.3.test.then_some(krate),
                key.3.features.as_ref(),
                usize::MAX,
            )
            .into_keys()
            .filter_map(|id| sites.get(&id))
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>();
        self.reached.borrow_mut().insert(key, found.clone());
        found
    }

    /// The sites the tests of `krate` that `selects` keeps reach, as libtest
    /// names them, with the item-level macro calls that may declare tests
    /// and the tests whose names only their attribute knows.
    pub(super) fn tests(
        &self,
        krate: usize,
        selects: impl Fn(&str, Ignored) -> bool,
        features: Option<&Features>,
    ) -> BTreeSet<Site> {
        let items = &self.workspace.program.crates[krate].unit.items;
        let entries = items
            .iter()
            .enumerate()
            .filter(|(_, item)| match item.test {
                Some(test) => {
                    !test.named || selects(&test_name(&item.module, &item.name), test.ignored)
                }
                None => item.kind == Kind::Anonymous,
            })
            .map(|(at, _)| (krate, at))
            .collect();
        self.reached(
            krate,
            entries,
            &[],
            Compiler {
                test: true,
                features: features.cloned(),
            },
        )
    }

    /// The sites `main` of `krate` reaches when its arguments are `words`.
    pub(super) fn main(
        &self,
        krate: usize,
        words: &[String],
        features: Option<&Features>,
    ) -> BTreeSet<Site> {
        let items = &self.workspace.program.crates[krate].unit.items;
        let entries = items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.name == "main" && item.module.is_empty() && item.owners.is_empty()
            })
            .map(|(at, _)| (krate, at))
            .collect();
        let test = self.workspace.program.crates[krate]
            .kind
            .split('+')
            .any(|kind| matches!(kind, "test" | "bench"));
        self.reached(
            krate,
            entries,
            words,
            Compiler {
                test,
                features: features.cloned(),
            },
        )
    }
}

/// Whether libtest keeps every test: no filter or skip, and ignored tests
/// left to their attribute.
pub(super) fn every_test(_: &str, ignored: Ignored) -> bool {
    ignored != Ignored::Always
}
