use acacia_pkg::resolved::{ResolvedEntry, ResolvedGraph};

use super::{CliError, Lockfile, LockfileEntry, Version};

pub(super) fn parse_engine_version(s: &str) -> Result<Version, CliError> {
    Version::parse(s).map_err(|source| CliError::InvalidVersion {
        kind: "engine version",
        value: s.to_string(),
        source,
    })
}

pub(super) fn parse_source_url(source: &str) -> String {
    // Source format: "git+URL?tag=..." or "git+URL?branch=..." etc.
    if let Some(rest) = source.strip_prefix("git+") {
        if let Some(idx) = rest.find('?') {
            rest[..idx].to_string()
        } else {
            rest.to_string()
        }
    } else {
        source.to_string()
    }
}

/// The lock entry of a resolved package, or `None` for a local one: a path
/// dependency or override has no commit, so it never reaches `packages.lock`.
pub(super) fn lockfile_entry(entry: &ResolvedEntry) -> Option<LockfileEntry> {
    if entry.is_local {
        return None;
    }
    Some(LockfileEntry {
        name: entry.name.clone(),
        version: entry.version.to_string(),
        source: entry.source.clone(),
        commit: entry.commit.clone(),
        dependencies: entry.dependencies.clone(),
    })
}

pub(super) fn graph_to_lockfile(graph: &ResolvedGraph) -> Lockfile {
    let mut lockfile = Lockfile::new();
    lockfile
        .packages
        .extend(graph.entries.iter().filter_map(lockfile_entry));
    lockfile
}

/// Replaces the lock entry of `name` with the one `graph` resolves, and
/// drops it when `name` resolves to a local package.
pub(super) fn relock_package(lockfile: &mut Lockfile, graph: &ResolvedGraph, name: &str) {
    if let Some(entry) = graph.find(name) {
        lockfile.remove(name);
        lockfile.packages.extend(lockfile_entry(entry));
    }
}

pub(super) fn to_pascal_case(s: &str) -> String {
    s.split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    upper + chars.as_str()
                }
            }
        })
        .collect()
}
