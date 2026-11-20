//! Project-owned Cargo workspaces and profiles.

use std::path::{Path, PathBuf};

/// The built-in tool apps share the engine workspace; game projects own theirs.
pub fn root(project: &Path) -> PathBuf {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let canonical = project.canonicalize().ok();
    for name in ["acacia-editor-app", "acacia-launcher-app"] {
        if canonical.is_some() && canonical == engine.join("crates").join(name).canonicalize().ok()
        {
            return engine.to_path_buf();
        }
    }
    project.to_path_buf()
}

/// Read profiles from the workspace that owns this project.
pub fn load(project: &Path) -> Result<toml::Table, String> {
    let path = root(project).join("Cargo.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("read project workspace {}: {error}", path.display()))?;
    let manifest: toml::Table = toml::from_str(&text)
        .map_err(|error| format!("parse project workspace {}: {error}", path.display()))?;
    if !manifest.get("workspace").is_some_and(toml::Value::is_table) {
        return Err(format!(
            "{} must declare the project's [workspace]",
            path.display()
        ));
    }
    Ok(manifest)
}

/// Copy the project's tables verbatim into a generated build graph.
pub fn profiles(project: &Path) -> Result<toml::Table, String> {
    match load(project)?.get("profile") {
        None => Ok(toml::Table::new()),
        Some(value) => value.as_table().cloned().ok_or_else(|| {
            format!(
                "profiles in {} must be tables",
                root(project).join("Cargo.toml").display()
            )
        }),
    }
}

pub fn profiles_toml(project: &Path) -> Result<String, String> {
    let profiles = profiles(project)?;
    toml::to_string(&toml::Table::from_iter([(
        "profile".into(),
        profiles.into(),
    )]))
    .map_err(|error| error.to_string())
}

/// Resolve a profile field through custom-profile inheritance.
pub fn profile_value(
    project: &Path,
    profile: &str,
    field: &str,
) -> Result<Option<toml::Value>, String> {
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
    Err(format!("cyclic Cargo profile inheritance at {name}"))
}

/// Initialize a new project with the engine's current defaults.
/// Existing projects are authored independently after creation.
pub fn write_default(project: &Path, members: &[&str]) -> Result<(), String> {
    let engine: toml::Table =
        toml::from_str(include_str!("../../../Cargo.toml")).map_err(|error| error.to_string())?;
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
    std::fs::write(
        project.join("Cargo.toml"),
        toml::to_string(&manifest).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "tests/cargo_workspace.rs"]
mod tests;
