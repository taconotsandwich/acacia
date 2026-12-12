//! The engine packages a change to a C# file reaches, read from the managed
//! source catalog that splits the engine, the editor and their tests by
//! package.

use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
};

use acacia_engine_packages::{
    EDITOR_CORE_PACKAGE, catalog, managed_engine_package_define,
    managed_sources::{ManagedSourceCatalog, PROJECTS},
    package_spec,
};

/// What a change to one C# path reaches.
#[derive(Debug, Eq, PartialEq)]
pub enum Reach {
    /// The packages its catalog groups name, and the editor package for a
    /// file of a test project inside the editor's folder, which builds
    /// against the editor: none for a common file of another test project,
    /// whose tests run under every profile.
    Packages(BTreeSet<&'static str>),
    /// Every package: a common engine or editor file, which every package
    /// builds on, or a file the catalog does not map.
    Full,
}

/// What a change to `path`, relative to the workspace root, reaches through
/// the groups of `sources` that own it.
pub fn reach(sources: &ManagedSourceCatalog, path: &Path) -> Reach {
    let editor = Path::new(PROJECTS[1]).parent().unwrap_or(Path::new(""));
    let mut packages = BTreeSet::new();
    let mut mapped = false;
    for project in &sources.projects {
        let folder = Path::new(&project.project).parent().unwrap_or(Path::new(""));
        let assembly = PROJECTS.contains(&project.project.as_str());
        for group in &project.groups {
            if !group.files.iter().any(|file| normalized(&folder.join(file)) == path) {
                continue;
            }
            if group.requirements.is_empty() && assembly {
                return Reach::Full;
            }
            mapped = true;
            if !assembly && folder.starts_with(editor) {
                packages.insert(EDITOR_CORE_PACKAGE);
            }
            packages.extend(
                group
                    .requirements
                    .iter()
                    .flatten()
                    .filter_map(|id| package_spec(id))
                    .map(|spec| spec.id),
            );
        }
    }
    if mapped { Reach::Packages(packages) } else { Reach::Full }
}

/// Engine package ids named by `ACACIA_ENGINE_PACKAGE_<ID>` symbols in the
/// C# `text`, the guards of package-specific parts of a file.
pub fn define_packages(text: &str) -> BTreeSet<&'static str> {
    const PREFIX: &str = "ACACIA_ENGINE_PACKAGE_";
    let mut packages = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut cursor = 0;
    while let Some(offset) = text[cursor..].find(PREFIX) {
        let start = cursor + offset;
        let end = start
            + text[start..]
                .bytes()
                .take_while(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || *byte == b'_')
                .count();
        cursor = end;
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            continue;
        }
        if end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
            continue;
        }
        let symbol = &text[start..end];
        packages.extend(
            catalog()
                .iter()
                .filter(|spec| managed_engine_package_define(spec.id) == symbol)
                .map(|spec| spec.id),
        );
    }
    packages
}

/// `path` with its `..` and `.` components resolved lexically.
fn normalized(path: &Path) -> PathBuf {
    let mut parts = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir => {}
            other => parts.push(other),
        }
    }
    parts
}
