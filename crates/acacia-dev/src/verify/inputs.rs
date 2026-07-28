use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use cargo_metadata::{DependencyKind, MetadataCommand};

use super::step::Step;

// The pathspec that scopes nothing: every fingerprint falls back to it, so a
// step whose inputs cannot be described exactly still re-runs on any change.
const WHOLE_TREE: &str = ".";

// Only these cargo subcommands compile a package graph that `cargo metadata`
// describes. `run` is deliberately absent: `cargo run -p acacia-dev -- <task>`
// names the harness, never the surface the task inspects.
const SCOPED_SUBCOMMANDS: &[&str] = &["build", "check", "test"];

// Root inputs every cargo invocation reads: the workspace manifest and lockfile
// pin versions and features, and the toolchain and cargo config decide which
// compiler and flags run. A pathspec matching nothing is empty to git, so
// listing files this repo happens not to carry costs nothing.
const CARGO_BASE_INPUTS: &[&str] = &[
    ".cargo",
    "Cargo.lock",
    "Cargo.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
];

// Managed builds and tests execute the checked-in C# tree and its generated
// native binding counterparts. The tool manifest pins ILVerify for the Weaver
// qualification step. Keeping this scope explicit prevents unrelated Rust-only
// changes from permanently invalidating every dotnet cache entry.
const DOTNET_INPUTS: &[&str] = &[".config/dotnet-tools.json", "bindings", "dotnet"];

// Repo trees a workspace package reads that no manifest declares. These build
// scripts mirror the shared `shaders/` tree into their own output, and
// acacia-project's scaffold loads `samples/catalog.toml` and copies the sample
// project it names -- so every test that creates a project from a template
// reads `samples/`.
const PACKAGE_EXTRA_INPUTS: &[(&str, &[&str])] = &[
    ("acacia-light2d", &["shaders"]),
    ("acacia-material", &["shaders"]),
    ("acacia-post", &["shaders"]),
    ("acacia-project", &["samples"]),
    ("acacia-render", &["shaders"]),
    ("acacia-ui-paint", &["shaders"]),
    ("acacia-vfx", &["shaders"]),
];

// Inputs a step reads that its package closure cannot describe. Keys are step
// names; `verify_step_extra_inputs_name_real_steps` fails if one stops matching.
pub(crate) const STEP_EXTRA_INPUTS: &[(&str, &[&str])] = &[
    // Its smoke feature loads the `samples/core` node file.
    ("deterministic acceptance scenarios", &["samples/core"]),
    // Reads every workspace manifest to assert the dependency boundaries.
    ("workspace dependency boundary contract", &[WHOLE_TREE]),
    // The acacia-dev test binary reads the managed csproj files, scaffolds from
    // `samples/`, and carries the dependency-boundary contract itself.
    ("dev runner unit tests", &[WHOLE_TREE]),
    // Greps the managed editor transport sources for duplicated route literals.
    (
        "editor route registry architecture tests",
        &["dotnet/Acacia/Editor"],
    ),
    // The CoreCLR runs play `samples/3d-minimal` through EditorHost, whose
    // managed routes reach Acacia.Editor, and building its scripts runs the
    // Weaver, the SourceGenerator and DocExtract -- so the whole managed tree,
    // not just Acacia.Engine, decides what these steps execute.
    (
        "CoreCLR scripted play",
        &["dotnet/Acacia", "samples/3d-minimal"],
    ),
    (
        "CoreCLR input injection",
        &["dotnet/Acacia", "samples/3d-minimal"],
    ),
    (
        "CoreCLR runtime API probe",
        &["dotnet/Acacia", "samples/3d-minimal"],
    ),
    // Its fixture assembly builds against the checked-in managed tree, so the
    // Acacia.Engine.dll whose ABI it reads back is decided by `dotnet/Acacia`.
    ("CoreCLR managed ABI handshake", &["dotnet/Acacia"]),
];

/// Input pathspecs for each step, positionally matching `steps`.
///
/// `cargo metadata` runs at most once per call, and only once a step actually
/// qualifies for a package closure; any failure leaves every step whole-tree.
pub(crate) fn step_pathspecs(root: &Path, steps: &[Step]) -> Vec<Vec<String>> {
    let mut graph = None;
    steps
        .iter()
        .map(|step| {
            if step.program == "dotnet" {
                let mut pathspecs: Vec<String> = DOTNET_INPUTS
                    .iter()
                    .map(|path| (*path).to_string())
                    .collect();
                pathspecs.extend(extra_inputs(STEP_EXTRA_INPUTS, step.name));
                return canonical(pathspecs);
            }
            let Some(packages) = cargo_scoped_packages(step) else {
                return whole_tree();
            };
            let graph = graph.get_or_insert_with(|| WorkspaceGraph::load(root));
            let Some(graph) = graph.as_ref() else {
                return whole_tree();
            };
            let Some(mut pathspecs) = graph.closure_pathspecs(&packages) else {
                return whole_tree();
            };
            pathspecs.extend(CARGO_BASE_INPUTS.iter().map(|path| (*path).to_string()));
            pathspecs.extend(extra_inputs(STEP_EXTRA_INPUTS, step.name));
            canonical(pathspecs)
        })
        .collect()
}

/// Packages a step's command scopes itself to, or `None` when the command is
/// not a package-scoped cargo build.
pub(crate) fn cargo_scoped_packages(step: &Step) -> Option<Vec<String>> {
    if step.program != "cargo" {
        return None;
    }
    let mut args = step.args.iter().copied();
    if !SCOPED_SUBCOMMANDS.contains(&args.next()?) {
        return None;
    }
    let mut packages = Vec::new();
    while let Some(arg) = args.next() {
        match arg {
            // Everything past the separator belongs to the test harness.
            "--" => break,
            "-p" | "--package" => packages.push(args.next()?.to_string()),
            _ => {
                if let Some(value) = arg.strip_prefix("--package=") {
                    packages.push(value.to_string());
                } else if arg.starts_with("-p") || arg.starts_with("--package") {
                    // An unrecognized spelling would silently narrow the closure.
                    return None;
                }
            }
        }
    }
    (!packages.is_empty()).then_some(packages)
}

fn whole_tree() -> Vec<String> {
    vec![WHOLE_TREE.to_string()]
}

fn extra_inputs(table: &[(&str, &[&str])], key: &str) -> Vec<String> {
    table
        .iter()
        .filter(|(name, _)| *name == key)
        .flat_map(|(_, paths)| paths.iter().map(|path| (*path).to_string()))
        .collect()
}

// Sorted and deduplicated so identical scopes share one memoized git scan, and
// collapsed once anything widened the set to the whole tree.
fn canonical(pathspecs: Vec<String>) -> Vec<String> {
    if pathspecs.iter().any(|path| path == WHOLE_TREE) {
        return whole_tree();
    }
    pathspecs
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

struct WorkspaceMember {
    directory: String,
    dependencies: Vec<(String, DependencyKind)>,
}

struct WorkspaceGraph {
    members: BTreeMap<String, WorkspaceMember>,
}

impl WorkspaceGraph {
    fn load(root: &Path) -> Option<Self> {
        let metadata = MetadataCommand::new()
            .current_dir(root)
            .no_deps()
            .exec()
            .ok()?;
        let mut members = BTreeMap::new();
        for package in &metadata.packages {
            let directory = package
                .manifest_path
                .parent()?
                .strip_prefix(&metadata.workspace_root)
                .ok()?
                .to_string();
            members.insert(
                package.name.as_ref().to_string(),
                WorkspaceMember {
                    // The workspace root itself would strip to the empty path.
                    directory: if directory.is_empty() {
                        WHOLE_TREE.to_string()
                    } else {
                        directory
                    },
                    dependencies: package
                        .dependencies
                        .iter()
                        .map(|dependency| (dependency.name.clone(), dependency.kind))
                        .collect(),
                },
            );
        }
        (!members.is_empty()).then_some(Self { members })
    }

    /// Directories of every workspace package a `cargo build`/`check`/`test` of
    /// `packages` compiles, plus the repo trees those packages read.
    ///
    /// Dev-dependencies count at the top level because `cargo test -p X` builds
    /// X's test targets, but not deeper: a dependency's own dev-dependencies are
    /// never compiled. Non-member dependencies are pinned by `Cargo.lock`, which
    /// every scope already carries.
    fn closure_pathspecs(&self, packages: &[String]) -> Option<Vec<String>> {
        let mut reached = BTreeSet::new();
        let mut pending = Vec::new();
        for name in packages {
            // An unknown package means a stale or misread command; widen instead.
            let member = self.members.get(name)?;
            if reached.insert(name.clone()) {
                pending.extend(self.member_dependencies(member, true));
            }
        }
        while let Some(name) = pending.pop() {
            if !reached.insert(name.clone()) {
                continue;
            }
            let Some(member) = self.members.get(&name) else {
                continue;
            };
            pending.extend(self.member_dependencies(member, false));
        }
        Some(
            reached
                .iter()
                .flat_map(|name| {
                    let directory = self.members[name].directory.clone();
                    std::iter::once(directory).chain(extra_inputs(PACKAGE_EXTRA_INPUTS, name))
                })
                .collect(),
        )
    }

    fn member_dependencies<'a>(
        &'a self,
        member: &'a WorkspaceMember,
        with_development: bool,
    ) -> impl Iterator<Item = String> + 'a {
        member
            .dependencies
            .iter()
            .filter(move |(dependency, kind)| {
                (with_development || *kind != DependencyKind::Development)
                    && self.members.contains_key(dependency)
            })
            .map(|(dependency, _)| dependency.clone())
    }
}
