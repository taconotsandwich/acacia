//! The items that reach a workspace binary at run time: through the path
//! Cargo gives an integration test, beside the running executable, or at a
//! literal path under the target folder near code that starts a process.

use std::collections::{BTreeMap, BTreeSet};

use super::program::{Id, Program};
use super::source::Kind;
use super::workspace::Workspace;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Site {
    /// Runs `<bin>` through `CARGO_BIN_EXE_<bin>`.
    BinExe(String),
    /// Runs `<bin>` beside the running executable. A test runs in `deps`,
    /// where Cargo leaves no bin by its plain name, so from a test only code
    /// that steps out of `deps` reaches one.
    Beside { bin: String, deps: bool },
    /// Runs `<bin>` in a folder under the workspace's target folder: an item
    /// whose literals, or its constants', name the path, near code that
    /// starts a process. A path no process start is near is data.
    TargetPath { folder: String, bin: String },
}

/// How far from an item that finds the running executable a bin's name may
/// sit: in a constant or helper it names, or in a caller that passes it.
const SIBLING_CALLEES: usize = 2;

/// The bin a literal names: its last path component, without the platform
/// suffix a `format!` or a Windows build appends.
fn bin_named<'a>(literal: &str, bins: &'a BTreeMap<String, String>) -> Option<&'a String> {
    let file = literal.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = file
        .strip_suffix("{}")
        .or_else(|| file.strip_suffix(".exe"))
        .unwrap_or(file);
    bins.get_key_value(stem).map(|(bin, _)| bin)
}

/// A literal path under the target folder, relative to the root.
fn target_path(literal: &str) -> Option<&str> {
    let path = literal.strip_prefix("./").unwrap_or(literal);
    (path == "target" || path.starts_with("target/")).then_some(path)
}

/// The site of a literal path under the target folder that names a bin.
fn target_site(literal: &str, bins: &BTreeMap<String, String>) -> Option<Site> {
    let path = target_path(literal)?;
    let bin = bin_named(path, bins)?;
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    Some(Site::TargetPath {
        folder: folder.to_owned(),
        bin: bin.clone(),
    })
}

/// Whether code near `id` starts a process: `id`, a caller, or what `id`
/// runs within [`SIBLING_CALLEES`] calls, a method only of a type that code
/// holds.
fn starts_process(program: &Program, id: Id) -> bool {
    let runs = program.reach([id], &[], program.links(id.0), SIBLING_CALLEES);
    runs.into_keys()
        .chain(program.callers(id).iter().copied())
        .any(|at| {
            program
                .item(at)
                .names
                .selected(&[])
                .iter()
                .any(|names| !names.spawns.is_empty())
        })
}

/// Every item's sites.
pub(super) fn sites(workspace: &Workspace) -> BTreeMap<Id, BTreeSet<Site>> {
    let program = &workspace.program;
    let mut found = BTreeMap::<Id, BTreeSet<Site>>::new();
    // The paths each item's frame names: its own, and those of the
    // constants it names, through constants that name constants.
    let mut paths = BTreeMap::<Id, BTreeSet<Site>>::new();
    for id in program.ids() {
        let item = program.item(id);
        let names = item.names.selected(&[]);
        let mut add = |site| {
            found.entry(id).or_default().insert(site);
        };
        let mut current_exe = false;
        for names in &names {
            for literal in &names.literals {
                if let Some(bin) = literal
                    .strip_prefix("CARGO_BIN_EXE_")
                    .and_then(|bin| workspace.bins.get_key_value(bin))
                {
                    add(Site::BinExe(bin.0.clone()));
                }
                if let Some(site) = target_site(literal, &workspace.bins) {
                    paths.entry(id).or_default().insert(site);
                }
            }
            current_exe |= names
                .paths
                .iter()
                .any(|path| path.last().is_some_and(|last| last == "current_exe"));
        }
        if current_exe {
            let (bins, deps) = sibling_bins(workspace, id);
            for bin in bins {
                add(Site::Beside { bin, deps });
            }
        }
    }
    let mut queue = paths
        .keys()
        .copied()
        .filter(|&id| program.item(id).kind == Kind::Value)
        .collect::<Vec<_>>();
    while let Some(value) = queue.pop() {
        let named = paths[&value].clone();
        for &caller in program.callers(value).iter() {
            let theirs = paths.entry(caller).or_default();
            let before = theirs.len();
            theirs.extend(named.iter().cloned());
            if theirs.len() > before && program.item(caller).kind == Kind::Value {
                queue.push(caller);
            }
        }
    }
    for (id, sites) in paths {
        if program.item(id).kind != Kind::Value && starts_process(program, id) {
            found.entry(id).or_default().extend(sites);
        }
    }
    found
}

/// The literals of `ids` and of the constants they name, transitively, in
/// order: each item's, then those of the constants it names.
fn literals(program: &Program, ids: impl IntoIterator<Item = Id>) -> Vec<&String> {
    fn visit<'a>(
        program: &'a Program,
        id: Id,
        seen: &mut BTreeSet<Id>,
        found: &mut Vec<&'a String>,
    ) {
        if !seen.insert(id) {
            return;
        }
        for names in program.item(id).names.selected(&[]) {
            found.extend(&names.literals);
        }
        for &callee in program.callees(id, &[]).iter() {
            if program.item(callee).kind == Kind::Value {
                visit(program, callee, seen, found);
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for id in ids {
        visit(program, id, &mut seen, &mut found);
    }
    found
}

/// The items within `depth` calls of `id`, and its callers.
fn near(program: &Program, id: Id, depth: usize) -> BTreeSet<Id> {
    let mut near = BTreeSet::from([id]);
    let mut frontier = vec![id];
    for _ in 0..depth {
        let mut next = Vec::new();
        for at in frontier {
            for &callee in program.callees(at, &[]).iter() {
                if near.insert(callee) {
                    next.push(callee);
                }
            }
        }
        frontier = next;
    }
    near.extend(program.callers(id).iter().copied());
    near
}

/// The bins named near an item that finds the running executable, and
/// whether that code names `deps`, the folder a test runs in.
fn sibling_bins(workspace: &Workspace, id: Id) -> (BTreeSet<String>, bool) {
    let program = &workspace.program;
    let literals = literals(program, near(program, id, SIBLING_CALLEES));
    let bins = literals
        .iter()
        .filter_map(|literal| bin_named(literal, &workspace.bins).cloned())
        .collect();
    (bins, literals.iter().any(|literal| *literal == "deps"))
}
