//! Project-owned Cargo workspaces and profiles.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ProjectWorkspaceError {
    #[error("read project workspace {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("parse project workspace {}: {source}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("{} must declare the project's [workspace]", path.display())]
    MissingWorkspaceTable { path: PathBuf },
    #[error("profiles in {} must be tables", path.display())]
    ProfilesNotTable { path: PathBuf },
    #[error(transparent)]
    SerializeToml(#[from] toml::ser::Error),
    #[error("cyclic Cargo profile inheritance at {profile}")]
    CyclicProfileInheritance { profile: String },
    #[error(transparent)]
    ParseEngineManifest(#[from] toml::de::Error),
    #[error("{source}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// The built-in tool apps share the engine workspace; game projects own theirs.
pub fn root(project: &Path) -> PathBuf {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let canonical = project.canonicalize().ok();
    for name in ["acacia-editor-app", "acacia-launcher-app"] {
        if canonical.is_some() && canonical == engine.join("crates").join(name).canonicalize().ok() {
            return engine.to_path_buf();
        }
    }
    project.to_path_buf()
}

/// Read profiles from the workspace that owns this project.
pub fn load(project: &Path) -> Result<toml::Table, ProjectWorkspaceError> {
    let path = root(project).join("Cargo.toml");
    let text = std::fs::read_to_string(&path).map_err(|source| ProjectWorkspaceError::Read {
        path: path.clone(),
        source,
    })?;
    let manifest: toml::Table = toml::from_str(&text).map_err(|source| ProjectWorkspaceError::Parse {
        path: path.clone(),
        source,
    })?;
    if !manifest.get("workspace").is_some_and(toml::Value::is_table) {
        return Err(ProjectWorkspaceError::MissingWorkspaceTable { path });
    }
    Ok(manifest)
}

/// Copy the project's tables verbatim into a generated build graph.
pub fn profiles(project: &Path) -> Result<toml::Table, ProjectWorkspaceError> {
    match load(project)?.get("profile") {
        None => Ok(toml::Table::new()),
        Some(value) => value
            .as_table()
            .cloned()
            .ok_or_else(|| ProjectWorkspaceError::ProfilesNotTable {
                path: root(project).join("Cargo.toml"),
            }),
    }
}

pub fn profiles_toml(project: &Path) -> Result<String, ProjectWorkspaceError> {
    let profiles = profiles(project)?;
    Ok(toml::to_string(&toml::Table::from_iter([(
        "profile".into(),
        profiles.into(),
    )]))?)
}

/// Resolve a profile field through custom-profile inheritance.
pub fn profile_value(
    project: &Path,
    profile: &str,
    field: &str,
) -> Result<Option<toml::Value>, ProjectWorkspaceError> {
    let profiles = profiles(project)?;
    let mut name = profile;
    let mut visited = std::collections::HashSet::new();
    while visited.insert(name) {
        let Some(table) = profiles.get(name).and_then(toml::Value::as_table) else {
            return Ok(None);
        };
        if let Some(value) = table.get(field) {
            return Ok(Some(value.clone()));
        }
        let Some(parent) = table.get("inherits").and_then(toml::Value::as_str) else {
            return Ok(None);
        };
        name = parent;
    }
    Err(ProjectWorkspaceError::CyclicProfileInheritance {
        profile: name.to_owned(),
    })
}

/// Initialize a new project with the engine's current defaults.
/// Existing projects are authored independently after creation.
pub fn write_default(project: &Path, members: &[&str]) -> Result<(), ProjectWorkspaceError> {
    let engine: toml::Table = toml::from_str(include_str!("../../../Cargo.toml"))?;
    let workspace = toml::Table::from_iter([
        ("resolver".into(), "3".into()),
        (
            "members".into(),
            toml::Value::Array(members.iter().map(|member| (*member).into()).collect()),
        ),
    ]);
    let manifest = toml::Table::from_iter([
        ("workspace".into(), workspace.into()),
        ("profile".into(), engine["profile"].clone()),
    ]);
    let path = project.join("Cargo.toml");
    let text = toml::to_string(&manifest)?;
    std::fs::write(&path, text).map_err(|source| ProjectWorkspaceError::Write { path, source })
}

#[cfg(test)]
#[path = "tests/cargo_workspace.rs"]
mod tests;
