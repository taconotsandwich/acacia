//! The items that reach a workspace binary at run time: through the path
//! Cargo gives an integration test, beside the running executable, at a
//! literal path under the target folder near code that starts a process, or
//! by starting Cargo to build one.

use std::collections::{BTreeMap, BTreeSet};

use super::program::{Features, Id, Program};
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
    /// Starts Cargo, which builds bins.
    Cargo(CargoSite),
}

/// A Cargo call read from its frame: the literals of the item that starts
/// Cargo, of the items it calls and of the constants they name, and of each
/// caller when the item names neither the subcommand nor a bin.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct CargoSite {
    /// The item that starts it, which names its build.
    pub(super) label: String,
    pub(super) bins: BTreeSet<String>,
    /// Whether it may run a bin it builds, as `cargo run`.
    pub(super) run: bool,
    pub(super) folder: SiteFolder,
    pub(super) release: bool,
}

/// Where a Cargo call leaves bins.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum SiteFolder {
    /// The target folder its environment names, as its parent's.
    Inherited,
    /// Somewhere under each of these folders, relative to the root.
    Under(BTreeSet<String>),
    /// A folder no literal names, such as a temporary one.
    Private,
}

/// How far from an item that finds the running executable a bin's name may
/// sit: in a constant or helper it names, or in a caller that passes it.
const SIBLING_CALLEES: usize = 2;

/// The Cargo subcommands that build bins.
const BUILDING: [&str; 5] = ["build", "run", "test", "bench", "rustc"];

/// The Cargo subcommands the workspace's code starts that build no bin in
/// the target folder: they read the workspace, or build elsewhere.
const OTHERS: [&str; 11] = [
    "check", "clippy", "doc", "hack", "install", "metadata", "miri", "tree", "bloat", "kani", "mutants",
];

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

/// Whether code near `id` starts a process other than Cargo, whose calls the
/// guard reads apart: `id`, a caller, or what `id` runs within
/// [`SIBLING_CALLEES`] calls, a method only of a type that code holds.
fn starts_process(
    program: &Program,
    id: Id,
    words: &[String],
    test: Option<usize>,
    features: Option<&Features>,
) -> bool {
    let runs = program.reach([id], words, program.links(id.0), test, features, SIBLING_CALLEES);
    runs.into_keys()
        .chain(callers(program, id, words, test, features))
        .any(|at| {
            program
                .selected(at, words, test, features)
                .iter()
                .any(|names| names.spawns.iter().any(|spawned| spawned != "cargo"))
                && !program.only_inspects(at, test)
        })
}

/// The existing caller candidates whose edges this invocation selects.
fn callers(program: &Program, id: Id, words: &[String], test: Option<usize>, features: Option<&Features>) -> Vec<Id> {
    program
        .callers(id)
        .iter()
        .copied()
        .filter(|&caller| program.admitted(caller, test))
        .filter(|&caller| program.callees(caller, words, test, features).contains(&id))
        .collect()
}

/// Every item's sites for the selected invocation context.
pub(super) fn sites(
    workspace: &Workspace,
    words: &[String],
    test: Option<usize>,
    features: Option<&Features>,
) -> BTreeMap<Id, BTreeSet<Site>> {
    let program = &workspace.program;
    let mut found = BTreeMap::<Id, BTreeSet<Site>>::new();
    // The paths each item's frame names: its own, and those of the
    // constants it names, through constants that name constants.
    let mut paths = BTreeMap::<Id, BTreeSet<Site>>::new();
    for id in program.ids() {
        if !program.admitted(id, test) {
            continue;
        }
        let names = program.selected(id, words, test, features);
        let directory_data = program.directory_data(id, &names, test);
        let mut add = |site| {
            found.entry(id).or_default().insert(site);
        };
        let mut current_exe = false;
        let mut cargo = false;
        for names in &names {
            for literal in &names.literals {
                if let Some(bin) = literal
                    .strip_prefix("CARGO_BIN_EXE_")
                    .and_then(|bin| workspace.bins.get_key_value(bin))
                {
                    add(Site::BinExe(bin.0.clone()));
                }
                if let Some(site) = target_site(literal, &workspace.bins).filter(|_| !directory_data.contains(literal))
                {
                    paths.entry(id).or_default().insert(site);
                }
                cargo |= literal == "CARGO";
            }
            cargo |= names.spawns.iter().any(|program| program == "cargo");
            current_exe |= names
                .paths
                .iter()
                .any(|path| path.last().is_some_and(|last| last == "current_exe"));
        }
        if current_exe {
            let (runners, deps) = sibling_bins(workspace, id, words, test, features);
            for (runner, bins) in runners {
                let sites = found.entry(runner).or_default();
                sites.extend(bins.into_iter().map(|bin| Site::Beside { bin, deps }));
            }
        }
        if cargo {
            let own = frame(program, id, words, test, features);
            let site = cargo_site(workspace, id, &own);
            // A frame that names its bins, a subcommand that builds none or
            // another workspace's manifest settles the call: no caller
            // changes what it builds.
            let whole =
                site.is_some() || subcommand(&own).is_some_and(|it| OTHERS.contains(&it)) || foreign(workspace, &own);
            if let Some(site) = site {
                found.entry(id).or_default().insert(Site::Cargo(site));
            }
            if !whole {
                // The subcommand or the bins come from each caller.
                for &caller in callers(program, id, words, test, features).iter() {
                    let mut theirs = own.clone();
                    theirs.extend(frame(program, caller, words, test, features));
                    if let Some(site) = cargo_site(workspace, caller, &theirs) {
                        found.entry(caller).or_default().insert(Site::Cargo(site));
                    }
                }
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
        for &caller in callers(program, value, words, test, features).iter() {
            let theirs = paths.entry(caller).or_default();
            let before = theirs.len();
            theirs.extend(named.iter().cloned());
            if theirs.len() > before && program.item(caller).kind == Kind::Value {
                queue.push(caller);
            }
        }
    }
    for (id, sites) in paths {
        if program.item(id).kind != Kind::Value && starts_process(program, id, words, test, features) {
            found.entry(id).or_default().extend(sites);
        }
    }
    found
}

/// The literals of a Cargo call `id` makes, in order: its own, then those
/// of the items it calls, and of the constants each names.
fn frame<'a>(
    program: &'a Program,
    id: Id,
    words: &[String],
    test: Option<usize>,
    features: Option<&Features>,
) -> Vec<&'a String> {
    let callees = program.callees(id, words, test, features);
    literals(
        program,
        std::iter::once(id).chain(callees.iter().copied()),
        words,
        test,
        features,
    )
}

/// The subcommand of a Cargo call: the first of its literals that names one.
fn subcommand<'a>(frame: &[&'a String]) -> Option<&'a str> {
    frame
        .iter()
        .map(|literal| literal.as_str())
        .find(|literal| BUILDING.contains(literal) || OTHERS.contains(literal))
}

/// The literals of `ids` and of the constants they name, transitively, in
/// order: each item's, then those of the constants it names.
fn literals<'a>(
    program: &'a Program,
    ids: impl IntoIterator<Item = Id>,
    words: &[String],
    test: Option<usize>,
    features: Option<&Features>,
) -> Vec<&'a String> {
    fn visit<'a>(
        program: &'a Program,
        id: Id,
        words: &[String],
        test: Option<usize>,
        features: Option<&Features>,
        seen: &mut BTreeSet<Id>,
        found: &mut Vec<&'a String>,
    ) {
        if !program.admitted(id, test) || !seen.insert(id) {
            return;
        }
        for names in program.selected(id, words, test, features) {
            found.extend(&names.literals);
        }
        for &callee in program.callees(id, words, test, features).iter() {
            if program.item(callee).kind == Kind::Value {
                visit(program, callee, words, test, features, seen, found);
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for id in ids {
        visit(program, id, words, test, features, &mut seen, &mut found);
    }
    found
}

/// The strings the variants `ids` use as values stand for, through a
/// `match` that maps each variant of their type to one: `Tool::Worker`
/// handed to a helper that looks up its name.
fn variant_literals<'a>(
    program: &'a Program,
    ids: impl IntoIterator<Item = Id>,
    words: &[String],
    test: Option<usize>,
    features: Option<&Features>,
) -> Vec<&'a String> {
    let mut found = Vec::new();
    for id in ids {
        if !program.admitted(id, test) {
            continue;
        }
        let owner = program.item(id).owners.first();
        for names in program.selected(id, words, test, features) {
            for path in &names.values {
                found.extend(program.variant_names(path, owner));
            }
        }
    }
    found
}

/// `id` and the items within `depth` calls of it.
fn within(
    program: &Program,
    id: Id,
    depth: usize,
    words: &[String],
    test: Option<usize>,
    features: Option<&Features>,
) -> BTreeSet<Id> {
    let mut within = BTreeSet::from([id]);
    let mut frontier = vec![id];
    for _ in 0..depth {
        let mut next = Vec::new();
        for at in frontier {
            for &callee in program.callees(at, words, test, features).iter() {
                if within.insert(callee) {
                    next.push(callee);
                }
            }
        }
        frontier = next;
    }
    within
}

/// The bins named near an item that finds the running executable, each
/// under the item that runs it, and whether that code names `deps`, the
/// folder a test runs in. A name in `id` or in what it calls within
/// [`SIBLING_CALLEES`] calls is run by `id`; a name a caller passes is run
/// by that caller, so code that reaches `id` through another caller runs
/// none of the bins it names. A variant whose type maps it to a name, as a
/// tool enum does, names that bin.
fn sibling_bins(
    workspace: &Workspace,
    id: Id,
    words: &[String],
    test: Option<usize>,
    features: Option<&Features>,
) -> (BTreeMap<Id, BTreeSet<String>>, bool) {
    let program = &workspace.program;
    let bins = |literals: &[&String]| {
        literals
            .iter()
            .filter_map(|literal| bin_named(literal, &workspace.bins).cloned())
            .collect::<BTreeSet<_>>()
    };
    let near = within(program, id, SIBLING_CALLEES, words, test, features);
    let mut own = literals(program, near.iter().copied(), words, test, features);
    let mut deps = own.iter().any(|literal| *literal == "deps");
    own.extend(variant_literals(program, near, words, test, features));
    let mut runners = BTreeMap::from([(id, bins(&own))]);
    for caller in callers(program, id, words, test, features) {
        let mut passed = literals(program, [caller], words, test, features);
        deps |= passed.iter().any(|literal| *literal == "deps");
        passed.extend(variant_literals(program, [caller], words, test, features));
        runners.entry(caller).or_default().extend(bins(&passed));
    }
    runners.retain(|_, bins| !bins.is_empty());
    (runners, deps)
}

/// Whether a Cargo call builds another workspace: it names `--manifest-path`
/// and manifests, none of them this workspace's or a member's.
fn foreign(workspace: &Workspace, literals: &[&String]) -> bool {
    let mut manifests = literals
        .iter()
        .filter(|literal| literal.ends_with("Cargo.toml"))
        .peekable();
    literals.iter().any(|literal| *literal == "--manifest-path")
        && manifests.peek().is_some()
        && !manifests.any(|manifest| {
            *manifest == "Cargo.toml"
                || workspace
                    .members
                    .values()
                    .any(|member| manifest.ends_with(&member.manifest))
        })
}

/// The Cargo calls `frame` reads as, when it names a building subcommand and
/// a member bin of the workspace: by their packages, manifests or `--bin`,
/// or every bin for `--workspace`. A manifest outside the workspace builds
/// none of its bins.
fn cargo_site(workspace: &Workspace, id: Id, literals: &[&String]) -> Option<CargoSite> {
    let program = &workspace.program;
    let subcommand = subcommand(literals).filter(|subcommand| BUILDING.contains(subcommand))?;
    if foreign(workspace, literals) {
        return None;
    }
    let mut named = BTreeSet::new();
    let mut packages = BTreeSet::new();
    for (at, literal) in literals.iter().enumerate() {
        if *literal == "--bin" {
            named.extend(
                literals
                    .get(at + 1)
                    .and_then(|bin| workspace.bins.get_key_value(bin.as_str()))
                    .map(|(bin, _)| bin.clone()),
            );
        } else if *literal == "--workspace" {
            packages.extend(workspace.members.keys().cloned());
        } else if workspace.members.contains_key(literal.as_str()) {
            packages.insert((*literal).clone());
        } else if let Some((package, _)) = workspace
            .members
            .iter()
            .find(|(_, member)| literal.ends_with(&member.manifest))
        {
            packages.insert(package.clone());
        }
    }
    // `--bin` narrows the build of the package that holds the bin; a package
    // named with none of its bins builds them all.
    let bins = packages
        .iter()
        .flat_map(|package| {
            let all = &workspace.members[package].bins;
            if all.iter().any(|bin| named.contains(bin)) {
                Vec::new()
            } else {
                all.clone()
            }
        })
        .chain(named.iter().cloned())
        .collect::<BTreeSet<_>>();
    if bins.is_empty() {
        return None;
    }
    let chooses = literals
        .iter()
        .any(|literal| *literal == "--target-dir" || *literal == "CARGO_TARGET_DIR");
    let folders = literals
        .iter()
        .filter_map(|literal| target_path(literal))
        .filter(|path| bin_named(path, &workspace.bins).is_none() && !path.contains('.'))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    let folder = match (chooses, folders.is_empty()) {
        (false, _) => SiteFolder::Inherited,
        (true, false) => SiteFolder::Under(folders),
        (true, true) => SiteFolder::Private,
    };
    let item = program.item(id);
    let krate = &program.crates[id.0];
    Some(CargoSite {
        label: format!(
            "{}::{}",
            krate.target,
            item.module
                .iter()
                .chain([&item.name])
                .cloned()
                .collect::<Vec<_>>()
                .join("::")
        ),
        bins,
        run: subcommand == "run",
        folder,
        release: literals.iter().any(|literal| *literal == "--release"),
    })
}
