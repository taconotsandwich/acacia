use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use acacia_pkg::{dependency::PackageDependency, lockfile::Lockfile, manifest::PackageManifest};

use super::package_checkout_oracle::{inspect_exact_checkout_files, require_package_lock_file};

/// acacia-pkg serializes every checkout through `.locks/<name>.lock` inside
/// the checkout root and keeps the lock file after the checkout completes.
const CHECKOUT_LOCKS_DIRECTORY: &str = ".locks";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct CheckoutIdentity {
    version: String,
    commit: String,
    release_marker: String,
    dependencies: Vec<(String, String)>,
    files_read_only: bool,
}

pub(in crate::scenario) fn inspect_checkouts(
    root: &Path,
    reviewed_lockfile: &Lockfile,
) -> Result<BTreeMap<String, CheckoutIdentity>, String> {
    let reviewed = reviewed_entries(reviewed_lockfile)?;
    let packages_root = acacia_paths::project_packages_dir(root);
    let metadata = match fs::symlink_metadata(&packages_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if reviewed.is_empty() {
                return Ok(BTreeMap::new());
            }
            return Err(format!(
                "CLI checkout root is absent for reviewed packages {:?}",
                reviewed.keys().collect::<Vec<_>>()
            ));
        }
        Err(error) => return Err(format!("inspect CLI checkout root: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "CLI checkout root {} is not one real directory",
            packages_root.display()
        ));
    }

    let lock_directories = usize::from(!reviewed.is_empty());
    let mut entries = read_bounded_directory(
        &packages_root,
        reviewed.len() + lock_directories,
        "CLI checkout root",
    )?;
    entries.sort_by_key(fs::DirEntry::file_name);
    if !reviewed.is_empty() {
        let locks = entries
            .iter()
            .position(|entry| entry.file_name() == CHECKOUT_LOCKS_DIRECTORY)
            .ok_or_else(|| {
                format!("CLI checkout root has no `{CHECKOUT_LOCKS_DIRECTORY}` directory")
            })?;
        require_exact_checkout_locks(&entries.remove(locks).path(), reviewed.keys().copied())?;
    }
    let mut checkouts = BTreeMap::new();
    for entry in entries {
        let checkout = entry.path();
        let metadata = fs::symlink_metadata(&checkout)
            .map_err(|error| format!("inspect CLI checkout type: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!(
                "CLI checkout entry {} is not one real directory",
                checkout.display()
            ));
        }
        let directory_name = entry
            .file_name()
            .into_string()
            .map_err(|_| "CLI checkout directory name is not UTF-8".to_owned())?;
        let expected = reviewed.get(directory_name.as_str()).ok_or_else(|| {
            format!("CLI checkout directory `{directory_name}` is not in the reviewed lock")
        })?;
        require_exact_checkout_inventory(&checkout)?;
        let source_repository = root.join(".c11-local-registry").join(&directory_name);
        let expected_source = format!(
            "git+{}?tag=v{}",
            source_repository.display(),
            expected.version
        );
        if expected.source != expected_source {
            return Err(format!(
                "reviewed CLI lock source `{}` is not `{expected_source}`",
                expected.source
            ));
        }
        let exact = inspect_exact_checkout_files(&checkout, &source_repository, &expected.commit)?;
        let manifest = PackageManifest::load(&checkout)
            .map_err(|error| format!("load CLI checkout manifest: {error}"))?;
        if manifest.package.name != directory_name || manifest.package.version != expected.version {
            return Err(format!(
                "CLI checkout directory `{directory_name}` contains package {} v{} instead of \
                 reviewed v{}",
                manifest.package.name, manifest.package.version, expected.version
            ));
        }
        let mut dependencies = manifest
            .dependencies
            .into_iter()
            .map(|(name, dependency)| match dependency {
                PackageDependency::Registry { version } => Ok((name, version)),
                other => Err(format!(
                    "CLI checkout `{directory_name}` dependency `{name}` is {other:?}, not registry"
                )),
            })
            .collect::<Result<Vec<_>, _>>()?;
        dependencies.sort();
        let files_read_only = reviewed_checkout_files()
            .iter()
            .map(|file| fs::metadata(checkout.join(file)))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("inspect CLI checkout permissions: {error}"))?
            .iter()
            .all(|metadata| metadata.permissions().readonly());
        insert_unique_checkout(
            &mut checkouts,
            manifest.package.name,
            CheckoutIdentity {
                version: manifest.package.version,
                commit: exact.commit_marker,
                release_marker: exact.release_marker,
                dependencies,
                files_read_only,
            },
        )?;
    }
    let observed = checkouts
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let expected = reviewed.keys().copied().collect::<BTreeSet<_>>();
    if observed != expected {
        return Err(format!(
            "CLI checkout packages differ: expected {expected:?}, observed {observed:?}"
        ));
    }
    Ok(checkouts)
}

fn reviewed_entries(
    lockfile: &Lockfile,
) -> Result<BTreeMap<&str, &acacia_pkg::lockfile::LockfileEntry>, String> {
    let mut reviewed = BTreeMap::new();
    for entry in &lockfile.packages {
        if reviewed.insert(entry.name.as_str(), entry).is_some() {
            return Err(format!(
                "reviewed CLI lock repeats package `{}`",
                entry.name
            ));
        }
    }
    Ok(reviewed)
}

pub(in crate::scenario) fn reviewed_checkout_identities(
    lockfile: &Lockfile,
) -> BTreeMap<String, CheckoutIdentity> {
    lockfile
        .packages
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                CheckoutIdentity {
                    version: entry.version.clone(),
                    commit: entry.commit.clone(),
                    release_marker: format!("{} {}\n", entry.name, entry.version),
                    dependencies: match entry.name.as_str() {
                        "c11-alpha" => {
                            vec![("c11-shared".to_owned(), ">=1.0.0, <3.0.0".to_owned())]
                        }
                        "c11-beta" => {
                            vec![("c11-shared".to_owned(), "^2.0.0".to_owned())]
                        }
                        "c11-shared" => Vec::new(),
                        other => panic!("unexpected reviewed CLI checkout `{other}`"),
                    },
                    files_read_only: true,
                },
            )
        })
        .collect()
}

fn require_exact_checkout_inventory(checkout: &Path) -> Result<(), String> {
    let expected = reviewed_checkout_files();
    let mut observed = BTreeSet::new();
    for entry in read_bounded_directory(checkout, expected.len(), "CLI checkout inventory")? {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("inspect CLI checkout inventory: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!(
                "CLI checkout inventory contains non-file path {}",
                path.display()
            ));
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "CLI checkout file name is not UTF-8".to_owned())?;
        if !observed.insert(name.clone()) {
            return Err(format!("CLI checkout inventory repeats `{name}`"));
        }
    }
    if observed != expected {
        return Err(format!(
            "CLI checkout inventory differs: expected {expected:?}, observed {observed:?}"
        ));
    }
    Ok(())
}

fn require_exact_checkout_locks<'a>(
    locks: &Path,
    packages: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let metadata = fs::symlink_metadata(locks)
        .map_err(|error| format!("inspect CLI checkout locks: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "CLI checkout locks {} is not one real directory",
            locks.display()
        ));
    }
    let expected = packages
        .map(|name| format!("{name}.lock"))
        .collect::<BTreeSet<_>>();
    let mut observed = BTreeSet::new();
    for entry in read_bounded_directory(locks, expected.len(), "CLI checkout locks")? {
        require_package_lock_file(&entry.path(), "CLI checkout lock")?;
        observed.insert(
            entry
                .file_name()
                .into_string()
                .map_err(|_| "CLI checkout lock name is not UTF-8".to_owned())?,
        );
    }
    if observed != expected {
        return Err(format!(
            "CLI checkout locks differ: expected {expected:?}, observed {observed:?}"
        ));
    }
    Ok(())
}

fn read_bounded_directory(
    directory: &Path,
    maximum_entries: usize,
    label: &str,
) -> Result<Vec<fs::DirEntry>, String> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory).map_err(|error| format!("read {label}: {error}"))? {
        if entries.len() == maximum_entries {
            return Err(format!(
                "{label} contains more than the exact {maximum_entries}-entry bound"
            ));
        }
        entries.push(entry.map_err(|error| format!("read {label} entry: {error}"))?);
    }
    Ok(entries)
}

fn reviewed_checkout_files() -> BTreeSet<String> {
    [".acacia-commit", "package-release.txt", "package.toml"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn insert_unique_checkout(
    checkouts: &mut BTreeMap<String, CheckoutIdentity>,
    name: String,
    identity: CheckoutIdentity,
) -> Result<(), String> {
    if checkouts.insert(name.clone(), identity).is_some() {
        return Err(format!(
            "CLI checkout inventory repeats logical package `{name}`"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/scenario/reviewed_cli/support/package_cli_checkout/mod.rs"]
mod tests;
