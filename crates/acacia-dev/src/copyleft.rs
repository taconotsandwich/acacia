//! Copyleft gate for the shipped player.
//!
//! `cargo-deny` reads the `license` field of each Rust crate. That is not the
//! question a game developer has to answer. A `-sys` crate can be permissively
//! licensed and still link a GPL or LGPL native library, and the native library
//! is what carries obligations into a shipped game -- FFmpeg through the WTFPL
//! `ffmpeg-sys-next` being exactly that shape. Native libraries are invisible to
//! `cargo-deny`, so this walks the player's own dependency closure and rejects
//! both a crate whose licence is copyleft and a crate known to link copyleft
//! native code whatever its own licence says.
//!
//! This preserves licensing options rather than implementing one. A player free
//! of copyleft native dependencies stays compatible with every outcome still
//! under consideration; one that has absorbed an LGPL decoder has already
//! foreclosed several.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use cargo_metadata::{CargoOpt, DependencyKind, Metadata, MetadataCommand, PackageId};

use crate::workspace_root;

/// What a game actually ships. `acacia-runtime` is the desktop player binary and
/// `acacia-runtime-cdylib` the Web and Android one
/// ([runtime.rs](crates/acacia-build/src/build/runtime.rs)); `acacia` is the
/// crate the game's own code links against.
const PLAYER_ROOTS: &[&str] = &["acacia", "acacia-runtime", "acacia-runtime-cdylib"];

/// SPDX fragments that make a single licence id copyleft.
///
/// `GPL` covers `GPL`, `LGPL`, and `AGPL` in every version and `-only` /
/// `-or-later` spelling. MPL-2.0 is absent on purpose: it is file-scope
/// copyleft, it is already on the [deny.toml](deny.toml) allowlist, and the
/// Symphonia demuxer this plan may adopt carries it.
///
/// These match one id, never a whole expression -- see `copyleft_licence`.
const COPYLEFT_TOKENS: &[&str] = &["GPL", "CECILL", "EUPL", "OSL-", "SSPL"];

/// Permissively licensed crates that link copyleft native code.
///
/// The pair is what `cargo-deny` cannot see: the crate's own licence is fine and
/// the library it binds is not. Grows only when a new one is found.
const NATIVE_COPYLEFT_CRATES: &[(&str, &str)] = &[
    ("ffmpeg-sys-next", "links FFmpeg, LGPL-2.1-or-later at best"),
    ("ffmpeg-next", "safe wrapper over ffmpeg-sys-next"),
];

/// Violations that already exist, each with the work that removes it.
///
/// A ratchet, not an allowlist: the gate fails if a violation appears that is
/// not listed here, and equally if a listed one is gone.
///
/// Empty since the video v1 backend split moved FFmpeg into `acacia-video-ffmpeg`,
/// which only the editor and the importer depend on. That emptiness is the
/// mechanical proof the split worked, and it is what fails if it regresses:
/// anything that puts a copyleft native library back on a player's path has to
/// be written down here to build, and writing it down is the argument.
const KNOWN_VIOLATIONS: &[(&str, &str)] = &[];

pub(crate) fn copyleft(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just copyleft".to_string());
    }
    let root = workspace_root()?;
    let metadata = MetadataCommand::new()
        .manifest_path(root.join("Cargo.toml"))
        .features(CargoOpt::AllFeatures)
        .exec()
        .map_err(|error| format!("read cargo metadata: {error}"))?;
    report(&find_violations(&metadata)?)
}

/// One offending crate and how the player reaches it.
struct Violation {
    package: String,
    reason: String,
    path: Vec<String>,
}

fn find_violations(metadata: &Metadata) -> Result<Vec<Violation>, String> {
    let by_id = metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package))
        .collect::<BTreeMap<_, _>>();
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or_else(|| "cargo metadata returned no resolve graph".to_string())?;
    let edges = resolve
        .nodes
        .iter()
        .map(|node| (node.id.clone(), shipped_dependencies(node)))
        .collect::<BTreeMap<_, _>>();

    let mut roots = Vec::new();
    for name in PLAYER_ROOTS {
        let id = by_id
            .iter()
            .find(|(_, package)| package.name.as_ref() == *name)
            .map(|(id, _)| id.clone())
            .ok_or_else(|| format!("player root `{name}` is not in the workspace"))?;
        roots.push(id);
    }

    let native = NATIVE_COPYLEFT_CRATES
        .iter()
        .copied()
        .collect::<BTreeMap<_, _>>();
    let mut violations = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue = roots
        .into_iter()
        .map(|id| vec![id])
        .collect::<VecDeque<Vec<PackageId>>>();
    while let Some(path) = queue.pop_front() {
        let id = path.last().expect("a path has a tail");
        if !seen.insert(id.clone()) {
            continue;
        }
        let package = by_id
            .get(id)
            .ok_or_else(|| format!("resolve graph names `{id}`, which has no package"))?;
        let name = package.name.as_ref();
        if let Some(reason) = native.get(name) {
            violations.push(Violation {
                package: name.to_owned(),
                reason: (*reason).to_owned(),
                path: path.iter().map(|id| crate_name(&by_id, id)).collect(),
            });
        } else if let Some(licence) = copyleft_licence(package.license.as_deref()) {
            violations.push(Violation {
                package: name.to_owned(),
                reason: format!("licensed {licence}"),
                path: path.iter().map(|id| crate_name(&by_id, id)).collect(),
            });
        }
        for dependency in edges.get(id).into_iter().flatten() {
            let mut next = path.clone();
            next.push(dependency.clone());
            queue.push_back(next);
        }
    }
    violations.sort_by(|left, right| left.package.cmp(&right.package));
    Ok(violations)
}

/// Dependencies that end up in the shipped artifact.
///
/// Dev-dependencies never ship, and build-dependencies run on the build host
/// rather than linking into the player, so neither can carry an obligation to a
/// game.
fn shipped_dependencies(node: &cargo_metadata::Node) -> Vec<PackageId> {
    node.deps
        .iter()
        .filter(|dep| {
            dep.dep_kinds
                .iter()
                .any(|kind| kind.kind == DependencyKind::Normal)
        })
        .map(|dep| dep.pkg.clone())
        .collect()
}

/// Whether an SPDX expression forces a copyleft term onto the shipped binary.
///
/// `OR` is the licensee's choice, so `MIT OR Apache-2.0 OR LGPL-2.1-or-later`
/// costs a game nothing. Three crates already in the player's closure are that
/// exact shape, and a substring test rejects all three. Copyleft only bites when
/// every alternative carries it.
fn copyleft_licence(license: Option<&str>) -> Option<&str> {
    let license = license?;
    expression_is_copyleft(license).then_some(license)
}

/// `AND` binds tighter than `OR` in SPDX, which is what splitting on `OR` first
/// gives us: the expression is copyleft when every alternative is, and an
/// alternative is copyleft when any of its required licences is.
fn expression_is_copyleft(expression: &str) -> bool {
    let alternatives = split_top_level(expression, " OR ");
    !alternatives.is_empty()
        && alternatives.into_iter().all(|alternative| {
            split_top_level(alternative, " AND ")
                .into_iter()
                .any(term_is_copyleft)
        })
}

fn term_is_copyleft(term: &str) -> bool {
    let term = term.trim();
    if let Some(inner) = term
        .strip_prefix('(')
        .and_then(|term| term.strip_suffix(')'))
    {
        return expression_is_copyleft(inner);
    }
    // `WITH` names an exception, which relaxes a copyleft licence rather than
    // replacing it: GPL WITH Classpath is still GPL.
    let id = term.split(" WITH ").next().unwrap_or(term);
    COPYLEFT_TOKENS.iter().any(|token| id.contains(token))
}

/// Split on `separator` outside any parenthesised group.
///
/// Every separator starts with a space, so testing only at a space byte keeps
/// the slice on a character boundary whatever the expression contains.
fn split_top_level<'a>(expression: &'a str, separator: &str) -> Vec<&'a str> {
    let bytes = expression.as_bytes();
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b' ' if depth == 0 && expression[index..].starts_with(separator) => {
                parts.push(&expression[start..index]);
                index += separator.len();
                start = index;
                continue;
            }
            _ => {}
        }
        index += 1;
    }
    parts.push(&expression[start..]);
    parts
}

fn crate_name(by_id: &BTreeMap<PackageId, &cargo_metadata::Package>, id: &PackageId) -> String {
    by_id
        .get(id)
        .map_or_else(|| id.to_string(), |package| package.name.to_string())
}

fn report(violations: &[Violation]) -> Result<(), String> {
    report_against(KNOWN_VIOLATIONS, violations)
}

/// The ratchet itself, taking the recorded list rather than reading it.
///
/// `KNOWN_VIOLATIONS` is empty, and staying empty is what the split bought. A
/// list that is empty by design cannot demonstrate either half of what a
/// ratchet does, so the tests hand this one they built.
fn report_against(known: &[(&str, &str)], violations: &[Violation]) -> Result<(), String> {
    let recorded = known;
    let known = known.iter().copied().collect::<BTreeMap<_, _>>();
    let found = violations
        .iter()
        .map(|violation| violation.package.as_str())
        .collect::<BTreeSet<_>>();

    let mut failures = Vec::new();
    for violation in violations {
        if known.contains_key(violation.package.as_str()) {
            continue;
        }
        failures.push(format!(
            "  {} ({}) reached by {}",
            violation.package,
            violation.reason,
            violation.path.join(" -> ")
        ));
    }
    for (package, rationale) in recorded {
        if !found.contains(package) {
            failures.push(format!(
                "  `{package}` is recorded as a known violation but the player no longer \
                 reaches it -- drop the entry ({rationale})"
            ));
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(format!(
        "engine copyleft gate: the shipped player's dependency closure does not match \
         the recorded state:\n{}",
        failures.join("\n")
    ))
}

#[cfg(test)]
#[path = "tests/copyleft/mod.rs"]
mod tests;
