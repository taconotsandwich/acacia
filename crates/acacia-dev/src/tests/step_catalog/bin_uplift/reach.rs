//! The sites a run of a compiled target reaches: those among the items its
//! tests or its `main` can call.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use super::program::Id;
use super::sites::{self, Site};
use super::source::Kind;
use super::workspace::Workspace;

/// A run: its crate, its entries and the words that choose arms.
type Run = (usize, Vec<Id>, Vec<String>);

pub(super) struct Analysis {
    pub(super) workspace: Workspace,
    sites: BTreeMap<Id, BTreeSet<Site>>,
    /// The sites each run reaches, by crate, entries and the words that
    /// choose arms, once found.
    reached: RefCell<BTreeMap<Run, BTreeSet<Site>>>,
}

/// Which compiled target of a package.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Target<'a> {
    Library,
    Binary(&'a str),
    /// An integration test, custom harness or benchmark.
    Test(&'a str),
}

impl Analysis {
    pub(super) fn new(workspace: Workspace) -> Analysis {
        let sites = sites::sites(&workspace);
        Analysis {
            workspace,
            sites,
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

    fn reached(&self, krate: usize, entries: Vec<Id>, words: &[String]) -> BTreeSet<Site> {
        let program = &self.workspace.program;
        let key = (krate, entries, program.dispatching(words));
        if let Some(found) = self.reached.borrow().get(&key) {
            return found.clone();
        }
        let found = program
            .reach(
                key.1.iter().copied(),
                &key.2,
                program.links(krate),
                usize::MAX,
            )
            .into_keys()
            .filter_map(|id| self.sites.get(&id))
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>();
        self.reached.borrow_mut().insert(key, found.clone());
        found
    }

    /// The sites the tests of `krate` reach, with the item-level macro calls
    /// that may declare tests.
    pub(super) fn tests(&self, krate: usize) -> BTreeSet<Site> {
        let items = &self.workspace.program.crates[krate].unit.items;
        let entries = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.test || item.kind == Kind::Anonymous)
            .map(|(at, _)| (krate, at))
            .collect();
        self.reached(krate, entries, &[])
    }

    /// The sites `main` of `krate` reaches when its arguments are `words`.
    pub(super) fn main(&self, krate: usize, words: &[String]) -> BTreeSet<Site> {
        let items = &self.workspace.program.crates[krate].unit.items;
        let entries = items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.name == "main" && item.module.is_empty() && item.owners.is_empty()
            })
            .map(|(at, _)| (krate, at))
            .collect();
        self.reached(krate, entries, words)
    }
}
