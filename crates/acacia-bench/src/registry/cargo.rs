use super::{BenchmarkTarget, Runner};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
};
use toml::Value;

struct Package {
    manifest: PathBuf,
    contents: Value,
}

pub(super) fn hydrate(
    root: &Path,
    targets: &mut BTreeMap<String, BenchmarkTarget>,
) -> Result<(), String> {
    let cargo_targets = targets
        .values()
        .filter(|target| cargo_kind(target.runner).is_some())
        .map(|target| target.id.as_str())
        .collect::<Vec<_>>();
    if cargo_targets.is_empty() {
        return Ok(());
    }
    let root = fs::canonicalize(root).map_err(|error| {
        format!(
            "benchmark targets {}: resolve workspace {}: {error}",
            cargo_targets.join(", "),
            root.display()
        )
    })?;
    let packages = packages(&root)
        .map_err(|error| format!("benchmark targets {}: {error}", cargo_targets.join(", ")))?;
    for target in targets.values_mut() {
        let Some(kind) = cargo_kind(target.runner) else {
            continue;
        };
        let package_name = target
            .package
            .as_deref()
            .ok_or_else(|| format!("{}: Cargo benchmark package is missing", target.id))?;
        let package = packages.get(package_name).ok_or_else(|| {
            format!(
                "{}: Cargo package {package_name} is not a member of {}",
                target.id,
                root.join("Cargo.toml").display()
            )
        })?;
        let name = if kind == "bench" {
            target.bench.as_deref()
        } else {
            target.example.as_deref()
        }
        .ok_or_else(|| format!("{}: Cargo {kind} name is missing", target.id))?;
        let entry = package
            .contents
            .get(kind)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_table)
            .find(|entry| entry.get("name").and_then(Value::as_str) == Some(name))
            .ok_or_else(|| {
                format!(
                    "{}: Cargo {kind} {name} is missing from {}",
                    target.id,
                    package.manifest.display()
                )
            })?;
        target.features = match entry.get("required-features") {
            None => Vec::new(),
            Some(value) => value
                .as_array()
                .ok_or_else(|| {
                    format!(
                        "{}: required-features for {kind} {name} must be an array in {}",
                        target.id,
                        package.manifest.display()
                    )
                })?
                .iter()
                .map(|value| {
                    value.as_str().map(str::to_owned).ok_or_else(|| {
                        format!(
                            "{}: required-features for {kind} {name} must contain strings in {}",
                            target.id,
                            package.manifest.display()
                        )
                    })
                })
                .collect::<Result<_, _>>()?,
        };
        let relative = package.manifest.strip_prefix(&root).map_err(|error| {
            format!(
                "{}: Cargo manifest {} is outside workspace {}: {error}",
                target.id,
                package.manifest.display(),
                root.display()
            )
        })?;
        target.project = Some(
            relative
                .to_str()
                .ok_or_else(|| {
                    format!(
                        "{}: Cargo manifest path is not Unicode: {}",
                        target.id,
                        relative.display()
                    )
                })?
                .to_owned(),
        );
    }
    Ok(())
}

fn cargo_kind(runner: Runner) -> Option<&'static str> {
    match runner {
        Runner::CargoCriterion
        | Runner::CargoInstructions
        | Runner::CargoCallgrind
        | Runner::CargoCounter => Some("bench"),
        Runner::CargoExample => Some("example"),
        _ => None,
    }
}

fn packages(root: &Path) -> Result<BTreeMap<String, Package>, String> {
    let canonical = fs::canonicalize(root)
        .map_err(|error| format!("resolve Cargo workspace {}: {error}", root.display()))?;
    let root = canonical.as_path();
    let manifest = root.join("Cargo.toml");
    let contents = read_manifest(&manifest)?;
    let mut packages = BTreeMap::new();
    let mut pending = VecDeque::new();
    if contents.get("package").is_some() {
        pending.push_back(manifest.clone());
    }
    let workspace = contents.get("workspace");
    let excluded = workspace_paths(workspace, "exclude", &manifest)?
        .into_iter()
        .map(|path| {
            let path = root.join(path);
            match fs::canonicalize(&path) {
                Ok(path) => Ok(path),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(normalize(&path)),
                Err(error) => Err(format!(
                    "resolve excluded Cargo package {}: {error}",
                    path.display()
                )),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    pending.extend(
        workspace_paths(workspace, "members", &manifest)?
            .into_iter()
            .map(|member| root.join(member).join("Cargo.toml")),
    );
    let inherited = workspace.and_then(|workspace| workspace.get("dependencies"));
    let mut visited = BTreeSet::new();
    while let Some(path) = pending.pop_front() {
        let normalized = normalize(&path);
        if !normalized.starts_with(root)
            || excluded
                .iter()
                .any(|excluded| normalized.starts_with(excluded))
        {
            continue;
        }
        let directory = path
            .parent()
            .ok_or_else(|| format!("Cargo manifest has no parent: {}", path.display()))?;
        let directory = fs::canonicalize(directory)
            .map_err(|error| format!("resolve Cargo package {}: {error}", directory.display()))?;
        if !directory.starts_with(root)
            || excluded
                .iter()
                .any(|excluded| directory.starts_with(excluded))
        {
            continue;
        }
        let path = fs::canonicalize(&path)
            .map_err(|error| format!("resolve Cargo manifest {}: {error}", path.display()))?;
        if !visited.insert(path.clone()) {
            continue;
        }
        let package = read_manifest(&path)?;
        pending.extend(dependency_paths(root, &path, &package, inherited)?);
        insert_package(&mut packages, path, package)?;
    }
    Ok(packages)
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn workspace_paths<'a>(
    workspace: Option<&'a Value>,
    field: &str,
    manifest: &Path,
) -> Result<Vec<&'a str>, String> {
    let Some(paths) = workspace.and_then(|workspace| workspace.get(field)) else {
        return Ok(Vec::new());
    };
    paths
        .as_array()
        .ok_or_else(|| {
            format!(
                "workspace {field} must be an array in {}",
                manifest.display()
            )
        })?
        .iter()
        .map(|path| {
            path.as_str().ok_or_else(|| {
                format!(
                    "workspace {field} must contain paths in {}",
                    manifest.display()
                )
            })
        })
        .collect()
}

fn dependency_paths(
    root: &Path,
    manifest: &Path,
    contents: &Value,
    inherited: Option<&Value>,
) -> Result<Vec<PathBuf>, String> {
    let parent = manifest
        .parent()
        .ok_or_else(|| format!("Cargo manifest has no parent: {}", manifest.display()))?;
    let mut paths = Vec::new();
    let tables = std::iter::once(contents).chain(
        contents
            .get("target")
            .and_then(Value::as_table)
            .into_iter()
            .flat_map(|targets| targets.values()),
    );
    for table in tables {
        for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
            let Some(dependencies) = table.get(section) else {
                continue;
            };
            let dependencies = dependencies.as_table().ok_or_else(|| {
                format!("Cargo {section} must be a table in {}", manifest.display())
            })?;
            for (name, dependency) in dependencies {
                let (base, dependency) =
                    if dependency.get("workspace").and_then(Value::as_bool) == Some(true) {
                        (
                            root,
                            inherited.and_then(|table| table.get(name)).ok_or_else(|| {
                                format!(
                                    "Cargo dependency {name} has no workspace definition in {}",
                                    manifest.display()
                                )
                            })?,
                        )
                    } else {
                        (parent, dependency)
                    };
                if let Some(path) = dependency.get("path") {
                    let path = path.as_str().ok_or_else(|| {
                        format!(
                            "Cargo dependency {name} path must be a string in {}",
                            manifest.display()
                        )
                    })?;
                    paths.push(base.join(path).join("Cargo.toml"));
                }
            }
        }
    }
    Ok(paths)
}

fn read_manifest(path: &Path) -> Result<Value, String> {
    let contents = fs::read_to_string(path)
        .map_err(|error| format!("read Cargo manifest {}: {error}", path.display()))?;
    toml::from_str(&contents)
        .map_err(|error| format!("parse Cargo manifest {}: {error}", path.display()))
}

fn insert_package(
    packages: &mut BTreeMap<String, Package>,
    manifest: PathBuf,
    contents: Value,
) -> Result<(), String> {
    let name = contents
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            format!(
                "Cargo manifest {} has no [package] name",
                manifest.display()
            )
        })?
        .to_owned();
    if let Some(previous) = packages.get(&name) {
        return Err(format!(
            "Cargo package {name} is declared by both {} and {}",
            previous.manifest.display(),
            manifest.display()
        ));
    }
    packages.insert(name, Package { manifest, contents });
    Ok(())
}

#[cfg(test)]
#[path = "../tests/registry/cargo.rs"]
mod tests;
