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

pub(super) fn graph_to_lockfile(graph: &acacia_pkg::resolved::ResolvedGraph) -> Lockfile {
    let mut lockfile = Lockfile::new();
    for entry in &graph.entries {
        if entry.is_local {
            continue;
        }
        lockfile.packages.push(LockfileEntry {
            name: entry.name.clone(),
            version: entry.version.to_string(),
            source: entry.source.clone(),
            commit: entry.commit.clone(),
            dependencies: entry.dependencies.clone(),
        });
    }
    lockfile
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
