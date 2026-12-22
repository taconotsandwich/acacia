//! The engine crates a runtime project's plugin crates may name.
//!
//! A game reaches the engine through `acacia`, the facade, and nothing else:
//! every other engine crate is internal and can change or disappear in any
//! engine update. That holds for every plugin kind: an importer plugin finds
//! its API in `acacia::editor::assets` and an editor plugin in
//! `acacia::editor`, both beside the plugin ABI in `acacia::plugin`. The
//! check reads the plugin's `Cargo.toml` and that of every path crate it
//! reaches, without running Cargo, so it fails before any build starts.

use std::{
    collections::{BTreeSet, VecDeque},
    path::{Path, PathBuf},
};

use super::{FACADE, NativePluginError};

/// The plugin feature whose optional dependencies only test builds link.
const TEST_FEATURE: &str = "acacia-tests";
/// The tables whose crates a build compiles into the plugin. Cargo compiles
/// no dev-dependency into it, so a game's own tests may name any crate.
const DEPENDENCY_TABLES: [&str; 2] = ["dependencies", "build-dependencies"];

/// One plugin crate as `[native_plugins]` or `[editor_plugins]` declares it.
pub(super) struct PluginCrate<'a> {
    pub key: &'a str,
    pub crate_dir: &'a Path,
    pub cargo_manifest: &'a toml::Value,
    /// The plugin features the project's `acacia.toml` turns on in every
    /// build.
    pub features: &'a [String],
}

/// Refuse the first engine crate other than `acacia` that the plugin, or a
/// path crate it reaches through its normal and build dependencies, names.
///
/// An engine crate is a name with `crates/<name>/Cargo.toml` under
/// `engine_root`; it is never read further. Manifests and names are visited
/// in order, so the reported crate is the same on every run.
pub(super) fn check(plugin: &PluginCrate<'_>, engine_root: &Path) -> Result<(), NativePluginError> {
    let workspace = workspace_dependencies(plugin.key, plugin.crate_dir)?;
    let mut visited = BTreeSet::from([plugin.crate_dir.to_path_buf()]);
    let mut pending = VecDeque::from([(plugin.crate_dir.to_path_buf(), plugin.cargo_manifest.clone(), true)]);
    while let Some((crate_dir, manifest, is_plugin)) = pending.pop_front() {
        for dependency in dependencies(&manifest, workspace.as_ref()) {
            if is_plugin && test_only(&manifest, plugin.features, &dependency.key) {
                continue;
            }
            if engine_root
                .join("crates")
                .join(&dependency.package)
                .join("Cargo.toml")
                .is_file()
            {
                if dependency.package != FACADE {
                    return Err(NativePluginError::InternalEngineDependency {
                        plugin: plugin.key.to_owned(),
                        manifest: crate_dir.join("Cargo.toml"),
                        replacement: replacement(engine_root, &dependency.package),
                        dependency: dependency.package,
                    });
                }
                continue;
            }
            let Some(path) = dependency.path else { continue };
            let base = if dependency.inherited {
                workspace
                    .as_ref()
                    .map_or(crate_dir.as_path(), |workspace| workspace.root.as_path())
            } else {
                crate_dir.as_path()
            };
            let Ok(member) = std::fs::canonicalize(base.join(path)) else {
                continue;
            };
            if visited.insert(member.clone()) {
                let member_manifest = read_manifest(plugin.key, &member.join("Cargo.toml"))?;
                pending.push_back((member, member_manifest, false));
            }
        }
    }
    Ok(())
}

/// One dependency a manifest declares, with `workspace = true` resolved.
struct Dependency {
    /// The key it is declared under, which features name.
    key: String,
    /// The package it names, renames resolved.
    package: String,
    path: Option<String>,
    /// Whether it came from `[workspace.dependencies]`, whose paths are
    /// relative to the workspace root.
    inherited: bool,
}

/// The normal and build dependencies of `manifest`, its `[target.*]` tables
/// included, in table and name order.
fn dependencies(manifest: &toml::Value, workspace: Option<&WorkspaceDependencies>) -> Vec<Dependency> {
    let targets = manifest
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(|targets| targets.values());
    std::iter::once(manifest)
        .chain(targets)
        .flat_map(|table| DEPENDENCY_TABLES.iter().filter_map(|name| table.get(*name)))
        .filter_map(toml::Value::as_table)
        .flat_map(|table| {
            let mut entries = table.iter().collect::<Vec<_>>();
            entries.sort_by_key(|&(key, _)| key);
            entries
        })
        .map(|(key, declared)| {
            let inherited = declared.get("workspace").and_then(toml::Value::as_bool) == Some(true);
            let source = match workspace {
                Some(workspace) if inherited => workspace.dependencies.get(key).unwrap_or(declared),
                _ => declared,
            };
            let package = source
                .get("package")
                .or_else(|| declared.get("package"))
                .and_then(toml::Value::as_str)
                .unwrap_or(key);
            Dependency {
                key: key.clone(),
                package: package.to_owned(),
                path: source.get("path").and_then(toml::Value::as_str).map(str::to_owned),
                inherited,
            }
        })
        .collect()
}

/// Whether the plugin's `acacia-tests` feature is the only one that turns on
/// the optional dependency declared as `key`, and neither another feature
/// nor the project's `features` turns on `acacia-tests`: only test builds
/// link it.
fn test_only(manifest: &toml::Value, project_features: &[String], key: &str) -> bool {
    let Some(features) = manifest.get("features").and_then(toml::Value::as_table) else {
        return false;
    };
    let entries = |feature: &toml::Value| {
        feature
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let enables = |entry: &str| {
        entry == TEST_FEATURE
            || entry.strip_prefix("dep:") == Some(key)
            || entry == key
            || entry.strip_prefix(key).is_some_and(|rest| rest.starts_with('/'))
    };
    features.get(TEST_FEATURE).is_some_and(|feature| {
        entries(feature)
            .iter()
            .any(|entry| entry.strip_prefix("dep:") == Some(key))
    }) && features
        .iter()
        .filter(|(name, _)| name.as_str() != TEST_FEATURE)
        .all(|(_, feature)| !entries(feature).iter().any(|entry| enables(entry)))
        && !project_features.iter().any(|entry| enables(entry))
}

/// The `[workspace.dependencies]` of the workspace the plugin belongs to: the
/// nearest manifest at or above its directory with a `[workspace]` table.
struct WorkspaceDependencies {
    root: PathBuf,
    dependencies: toml::Table,
}

fn workspace_dependencies(plugin: &str, crate_dir: &Path) -> Result<Option<WorkspaceDependencies>, NativePluginError> {
    for directory in crate_dir.ancestors() {
        let path = directory.join("Cargo.toml");
        if !path.is_file() {
            continue;
        }
        let manifest = read_manifest(plugin, &path)?;
        let Some(workspace) = manifest.get("workspace") else {
            continue;
        };
        let dependencies = workspace
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_default();
        return Ok(Some(WorkspaceDependencies {
            root: directory.to_path_buf(),
            dependencies,
        }));
    }
    Ok(None)
}

fn read_manifest(plugin: &str, path: &Path) -> Result<toml::Value, NativePluginError> {
    let text = std::fs::read_to_string(path).map_err(|source| NativePluginError::ReadManifest {
        plugin: plugin.to_owned(),
        path: path.to_path_buf(),
        source,
    })?;
    toml::from_str(&text).map_err(|source| NativePluginError::ParseManifest {
        plugin: plugin.to_owned(),
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

/// What a game can name in place of `dependency`, read from the facade's
/// `src/lib.rs` and the package catalog: the facade modules that hold the
/// crate's script API, or, for a crate without one, those its package's own
/// features turn on. An engine crate has far more than its script API, so the
/// answer names what is public and never promises the rest.
fn replacement(engine_root: &Path, dependency: &str) -> String {
    let modules = facade_modules(engine_root);
    let package_features = acacia_engine_packages::catalog()
        .iter()
        .filter(|package| package.crates.contains(&dependency))
        .flat_map(|package| package.facade_features)
        .copied()
        .collect::<Vec<_>>();
    let own = modules
        .iter()
        .filter(|module| module.crate_name == dependency)
        .collect::<Vec<_>>();
    if !own.is_empty() {
        return format!("the public part of it is in {}", module_paths(&own, &package_features));
    }
    let of_package = modules
        .iter()
        .filter(|module| {
            !module.needs.is_empty()
                && module
                    .needs
                    .iter()
                    .all(|any| any.iter().any(|feature| package_features.contains(&feature.as_str())))
        })
        .collect::<Vec<_>>();
    if !of_package.is_empty() {
        return format!(
            "nothing of it is public, and the public part of its package is in {}",
            module_paths(&of_package, &package_features)
        );
    }
    "nothing of it is public, so no part of `acacia` replaces it".to_owned()
}

/// The path of each of `modules` that is not inside another of them, with the
/// features a game turns on for it: those of `package_features` alone where
/// they are enough.
fn module_paths(modules: &[&FacadeModule], package_features: &[&str]) -> String {
    let mut paths: Vec<(&str, String)> = Vec::new();
    for module in modules {
        let inside_another = modules
            .iter()
            .any(|outer| module.name.starts_with(&format!("{}::", outer.name)));
        if inside_another || paths.iter().any(|(name, _)| *name == module.name) {
            continue;
        }
        let needs = modules
            .iter()
            .filter(|other| other.name == module.name)
            .map(|other| &other.needs)
            .min_by_key(|needs| needs.len())
            .unwrap_or(&module.needs);
        let needs = needs
            .iter()
            .map(|any| {
                let of_package = any
                    .iter()
                    .filter(|feature| package_features.contains(&feature.as_str()))
                    .cloned()
                    .collect::<Vec<_>>();
                let enough = if of_package.is_empty() { any } else { &of_package };
                enough
                    .iter()
                    .map(|feature| format!("`{feature}`"))
                    .collect::<Vec<_>>()
                    .join(" or ")
            })
            .collect::<Vec<_>>();
        let path = if needs.is_empty() {
            format!("`acacia::{}`", module.name)
        } else {
            format!("`acacia::{}` (feature {})", module.name, needs.join(" and "))
        };
        paths.push((&module.name, path));
    }
    paths.into_iter().map(|(_, path)| path).collect::<Vec<_>>().join(", ")
}

/// One facade module that holds a crate's script API, with the features of
/// the `#[cfg]`s that turn it on. At the top level that is one
/// `pub use <crate>::script as <module>;`, one `pub use <crate>::script::<module>;`
/// for a crate whose script module holds a submodule per dimension, or one
/// `pub use <crate> as <module>;` for a crate the facade exposes whole. Inside
/// a module the facade declares, each `pub use <crate>::script::...` puts the
/// crate in that module, under its own `#[cfg]` and those of the modules
/// around it.
struct FacadeModule {
    /// The package the module's crate is, the facade's renames resolved.
    crate_name: String,
    /// Its path under `acacia`, such as `audio` or `editor::assets`.
    name: String,
    /// The features it is behind: one of each list has to be on. A list that
    /// another list already satisfies is left out.
    needs: Vec<Vec<String>>,
}

fn facade_modules(engine_root: &Path) -> Vec<FacadeModule> {
    let facade = engine_root.join("crates").join(FACADE);
    let Ok(source) = std::fs::read_to_string(facade.join("src/lib.rs")) else {
        return Vec::new();
    };
    let renames = std::fs::read_to_string(facade.join("Cargo.toml"))
        .ok()
        .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
        .and_then(|manifest| manifest.get("dependencies").and_then(toml::Value::as_table).cloned())
        .unwrap_or_default();
    let package = |key: String| {
        renames
            .get(&key)
            .and_then(|dependency| dependency.get("package"))
            .and_then(toml::Value::as_str)
            .map_or(key, str::to_owned)
    };
    let is_ident = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let mut modules = Vec::new();
    let mut features = Vec::new();
    // The modules the facade declares around the current line, innermost
    // last: the indentation of each `pub mod <name> {`, its name and the
    // features of its `#[cfg]`. Only a `<crate>::script` path inside one puts
    // a crate there, so what `__private` re-exports, and glam and uuid in
    // `mathematics`, are not modules.
    let mut declared: Vec<(usize, String, Vec<String>)> = Vec::new();
    for line in source.lines() {
        let text = line.trim_start();
        let indent = line.len() - text.len();
        if text == "}" && declared.last().is_some_and(|(open, ..)| *open == indent) {
            declared.pop();
            continue;
        }
        if text.starts_with("#[cfg(") {
            features = text
                .split("feature = \"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .map(str::to_owned)
                .collect();
            continue;
        }
        if let Some(name) = text.strip_prefix("pub mod ").and_then(|rest| rest.strip_suffix(" {")) {
            declared.push((indent, name.to_owned(), std::mem::take(&mut features)));
            continue;
        }
        let module = if declared.is_empty() {
            top_level_module(text, is_ident)
        } else {
            text.strip_prefix("pub use ")
                .and_then(|rest| rest.split_once("::script::"))
                .filter(|(crate_ident, _)| is_ident(crate_ident))
                .map(|(crate_ident, _)| {
                    let path = declared.iter().map(|(_, name, _)| name.as_str()).collect::<Vec<_>>();
                    (crate_ident, path.join("::"))
                })
        };
        if let Some((crate_ident, name)) = module {
            let around = declared.iter().rev().map(|(_, _, features)| features.clone());
            let mut needs: Vec<Vec<String>> = Vec::new();
            for any in std::iter::once(std::mem::take(&mut features)).chain(around) {
                let satisfied = needs
                    .iter()
                    .any(|inner| inner.iter().all(|feature| any.contains(feature)));
                if !any.is_empty() && !satisfied {
                    needs.push(any);
                }
            }
            modules.push(FacadeModule {
                crate_name: package(crate_ident.replace('_', "-")),
                name,
                needs,
            });
        } else if !text.starts_with("#[") {
            features.clear();
        }
    }
    modules
}

/// The crate and module name of one top-level `pub use` of the facade that
/// re-exports a crate's script module or a crate whole.
fn top_level_module(line: &str, is_ident: impl Fn(&str) -> bool) -> Option<(&str, String)> {
    line.strip_prefix("pub use ")
        .and_then(|rest| rest.strip_suffix(';'))
        .and_then(|rest| {
            let (path, alias) = match rest.split_once(" as ") {
                Some((path, alias)) => (path, Some(alias)),
                None => (rest, None),
            };
            let (crate_ident, name) = match (path.split_once("::script"), alias) {
                (Some((crate_ident, "")), alias) => (crate_ident, alias.unwrap_or("script")),
                (Some((crate_ident, submodule)), alias) => {
                    (crate_ident, alias.unwrap_or(submodule.strip_prefix("::")?))
                }
                (None, Some(alias)) => (path, alias),
                (None, None) => return None,
            };
            (is_ident(crate_ident) && is_ident(name)).then(|| (crate_ident, name.to_owned()))
        })
}

#[cfg(test)]
#[path = "../tests/native_plugins/engine_dependencies.rs"]
mod tests;
