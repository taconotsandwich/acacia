use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use cargo_metadata::{Message, Metadata, Package, PackageId, TargetKind};

use acacia_dev_support::cargo_subcommand_command;

pub(super) fn cargo_command(template: &Command, subcommand: &str) -> Command {
    let mut command = cargo_subcommand_command(subcommand);
    command.current_dir(template.get_current_dir().expect("snapshot working directory"));
    for (key, value) in template.get_envs() {
        if let Some(value) = value {
            command.env(key, value);
        } else {
            command.env_remove(key);
        }
    }
    command
}

pub(super) fn metadata(template: &Command) -> Result<Metadata, String> {
    read_metadata(cargo_command(template, "metadata"))
}

pub(super) fn metadata_at(root: &Path) -> Result<Metadata, String> {
    let mut command = Command::new("cargo");
    command.current_dir(root).arg("metadata");
    read_metadata(command)
}

fn read_metadata(mut command: Command) -> Result<Metadata, String> {
    let output = command
        .args(["--locked", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|error| format!("inspect mutation workspace: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "inspect mutation workspace: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| format!("parse mutation workspace metadata: {error}"))
}

pub(super) fn packages<'a>(metadata: &'a Metadata, changed: Option<&[PathBuf]>) -> Vec<&'a Package> {
    let members: Vec<_> = metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .collect();
    let Some(changed) = changed else {
        return members;
    };
    let owners: BTreeSet<_> = changed
        .iter()
        .filter_map(|path| {
            let path = metadata.workspace_root.as_std_path().join(path);
            members
                .iter()
                .filter(|package| {
                    path.starts_with(
                        package
                            .manifest_path
                            .parent()
                            .expect("manifest directory")
                            .as_std_path(),
                    )
                })
                .max_by_key(|package| package.manifest_path.as_str().len())
                .map(|package| &package.id)
        })
        .collect();
    members
        .into_iter()
        .filter(|package| owners.contains(&package.id))
        .collect()
}

pub(super) fn package_names(metadata: &Metadata, changed: Option<&[PathBuf]>) -> Vec<String> {
    packages(metadata, changed)
        .into_iter()
        .map(|package| package.name.to_string())
        .collect()
}

pub(super) fn named_packages<'a>(metadata: &'a Metadata, names: &[String]) -> Result<Vec<&'a Package>, String> {
    names
        .iter()
        .map(|name| {
            metadata
                .packages
                .iter()
                .find(|package| metadata.workspace_members.contains(&package.id) && package.name.as_str() == name)
                .ok_or_else(|| format!("mutation package {name} is missing from the snapshot"))
        })
        .collect()
}

/// The sources of `packages` this host does not compile when cargo builds
/// `selected`, every target, with `features`: as cargo-mutants' test
/// commands build them. Refuses a production source of `packages` the host
/// compiles that cargo-mutants never lists, unless `.config` names it.
pub(super) fn exclude(
    template: &Command,
    packages: &[&Package],
    selected: &[&Package],
    features: &[String],
) -> Result<Vec<String>, String> {
    let root = template.get_current_dir().expect("snapshot working directory");
    let mut command = cargo_command(template, "check");
    command.args(["--locked", "--all-targets", "--message-format=json"]);
    for package in selected {
        command.args(["-p", package.name.as_str()]);
    }
    command.args(features);
    let output = command
        .output()
        .map_err(|error| format!("check host mutation sources: {error}"))?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        for message in Message::parse_stream(output.stdout.as_slice()) {
            if let Ok(Message::CompilerMessage(message)) = message
                && let Some(rendered) = message.message.rendered
            {
                eprint!("{rendered}");
            }
        }
        return Err(format!("check host mutation sources failed with {}", output.status));
    }
    let mut compiled = BTreeSet::new();
    let mut production = BTreeSet::new();
    let mut found: BTreeSet<PackageId> = BTreeSet::new();
    for message in Message::parse_stream(output.stdout.as_slice()) {
        let message = message.map_err(|error| format!("parse host compiler output: {error}"))?;
        let Message::CompilerArtifact(artifact) = message else {
            continue;
        };
        if !packages.iter().any(|package| package.id == artifact.package_id) {
            continue;
        }
        for file in &artifact.filenames {
            let Some(dep_info) = dep_info_path(file.as_std_path()) else {
                continue;
            };
            if !dep_info.is_file() {
                continue;
            }
            let contents =
                fs::read_to_string(&dep_info).map_err(|error| format!("read {}: {error}", dep_info.display()))?;
            let sources = parse_dep_info(root, &contents)?;
            if is_production(&artifact.target.kind, artifact.profile.test) {
                production.extend(sources.iter().cloned());
            }
            compiled.extend(sources);
            found.insert(artifact.package_id.clone());
        }
    }
    for package in packages {
        if !found.contains(&package.id) {
            return Err(format!("no host dep-info for mutation package {}", package.name));
        }
    }
    let names: Vec<String> = packages.iter().map(|package| package.name.to_string()).collect();
    super::unlisted::judge(
        root,
        &names,
        &production,
        &super::unlisted::listed(root, &names)?,
        &super::unlisted::load(root)?,
    )?;
    let mut sources = BTreeSet::new();
    for package in packages {
        collect_sources(
            root,
            package
                .manifest_path
                .parent()
                .expect("manifest directory")
                .as_std_path(),
            &mut sources,
        )?;
    }
    sources.extend(mutant_sources(root, packages)?);
    exclude_set(root, &sources, &compiled)
}

/// Keep cargo-mutants' spelling of module paths, including `..` components:
/// exclusions match those names, while dep-info records canonical sources.
fn mutant_sources(root: &Path, packages: &[&Package]) -> Result<BTreeSet<PathBuf>, String> {
    #[derive(serde::Deserialize)]
    struct Source {
        file: PathBuf,
    }
    let names: Vec<_> = packages.iter().map(|package| package.name.to_string()).collect();
    let listed = super::ledger::list(root, &names)?;
    let sources: Vec<Source> =
        serde_json::from_slice(&listed).map_err(|error| format!("read listed mutation sources: {error}"))?;
    Ok(sources.into_iter().map(|source| source.file).collect())
}

/// A library, binary or procedural macro built outside a test profile: the
/// code a package ships, which cargo-mutants must reach.
fn is_production(kinds: &[TargetKind], test: bool) -> bool {
    !test
        && kinds.iter().any(|kind| {
            matches!(
                kind,
                TargetKind::Lib
                    | TargetKind::RLib
                    | TargetKind::DyLib
                    | TargetKind::CDyLib
                    | TargetKind::StaticLib
                    | TargetKind::ProcMacro
                    | TargetKind::Bin
            )
        })
}

fn dep_info_path(artifact: &Path) -> Option<PathBuf> {
    let stem = artifact.file_stem()?.to_str()?;
    let is_library = artifact
        .extension()
        .is_some_and(|extension| matches!(extension.to_str(), Some("rmeta" | "rlib" | "so" | "dylib" | "dll")));
    let stem = if is_library {
        stem.strip_prefix("lib").unwrap_or(stem)
    } else {
        stem
    };
    Some(artifact.with_file_name(format!("{stem}.d")))
}

fn parse_dep_info(root: &Path, contents: &str) -> Result<BTreeSet<PathBuf>, String> {
    let contents = contents.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut sources = BTreeSet::new();
    for line in contents.lines().filter(|line| !line.starts_with('#')) {
        let Some((_, dependencies)) = line.split_once(": ") else {
            continue;
        };
        let mut paths = Vec::new();
        let mut path = String::new();
        let mut characters = dependencies.chars().peekable();
        while let Some(character) = characters.next() {
            match character {
                '\\' => {
                    if let Some(escaped) = characters.next() {
                        path.push(escaped);
                    }
                }
                '$' if characters.peek() == Some(&'$') => {
                    characters.next();
                    path.push('$');
                }
                character if character.is_whitespace() => {
                    if !path.is_empty() {
                        paths.push(std::mem::take(&mut path));
                    }
                }
                character => path.push(character),
            }
        }
        if !path.is_empty() {
            paths.push(path);
        }
        for path in paths {
            let path = PathBuf::from(path);
            let path = if path.is_absolute() { path } else { root.join(path) };
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            if !path.starts_with(root) {
                continue;
            }
            if path
                .strip_prefix(root)
                .is_ok_and(|relative| relative.components().any(|component| component.as_os_str() == "target"))
            {
                continue;
            }
            let path = path
                .canonicalize()
                .map_err(|error| format!("resolve dep-info source {}: {error}", path.display()))?;
            if let Ok(relative) = path.strip_prefix(root)
                && !relative.components().any(|component| component.as_os_str() == "target")
            {
                sources.insert(relative.to_owned());
            }
        }
    }
    Ok(sources)
}

fn collect_sources(root: &Path, directory: &Path, sources: &mut BTreeSet<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|error| format!("read {}: {error}", directory.display()))? {
        let entry = entry.map_err(|error| format!("read source entry: {error}"))?;
        let kind = entry
            .file_type()
            .map_err(|error| format!("inspect source entry: {error}"))?;
        if kind.is_dir() && entry.file_name() != "target" {
            collect_sources(root, &entry.path(), sources)?;
        } else if kind.is_file() && entry.path().extension().is_some_and(|extension| extension == "rs") {
            let path = entry.path();
            let relative = path.strip_prefix(root).map_err(|error| error.to_string())?;
            sources.insert(relative.to_owned());
        }
    }
    Ok(())
}

fn exclude_set(root: &Path, sources: &BTreeSet<PathBuf>, compiled: &BTreeSet<PathBuf>) -> Result<Vec<String>, String> {
    let mut excluded = Vec::new();
    for path in sources {
        let path_text = path
            .to_str()
            .ok_or_else(|| format!("mutation source path is not UTF-8: {}", path.display()))?;
        if path_text.contains(['*', '?', '[', ']', '{', '}']) {
            return Err(format!(
                "mutation source path contains a glob metacharacter: {path_text}"
            ));
        }
        let resolved = root
            .join(path)
            .canonicalize()
            .map_err(|error| format!("resolve mutation source {path_text}: {error}"))?;
        let relative = resolved
            .strip_prefix(root)
            .map_err(|error| format!("mutation source {path_text} is outside the snapshot: {error}"))?;
        if !compiled.contains(relative) {
            excluded.push(path_text.replace(std::path::MAIN_SEPARATOR, "/"));
        }
    }
    Ok(excluded)
}

#[cfg(test)]
#[path = "../tests/mutants/host_files.rs"]
mod tests;
