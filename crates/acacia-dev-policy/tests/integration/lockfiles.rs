use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    path::Path,
};

use acacia_dev_support::{git_source_files, workspace_root};

const LOCKFILE: &str = "Cargo.lock";

#[test]
fn standalone_lockfiles_pin_the_versions_the_workspace_pins() {
    let root = workspace_root().unwrap();
    let workspace = registry_versions(&root.join(LOCKFILE));
    let standalone = git_source_files::collect_workspace_files(&root, |path| {
        path.file_name() == Some(OsStr::new(LOCKFILE)) && path != Path::new(LOCKFILE)
    })
    .unwrap();
    assert!(!standalone.is_empty(), "git listed no standalone lockfile");

    let mut problems = Vec::new();
    for lockfile in &standalone {
        for (name, versions) in registry_versions(&root.join(lockfile)) {
            let Some(pinned) = workspace.get(&name) else { continue };
            for version in versions.difference(pinned) {
                let pinned = pinned.iter().map(String::as_str).collect::<Vec<_>>().join(" or ");
                problems.push(format!(
                    "{}: {name} is {version}, the workspace pins {pinned}",
                    lockfile.display()
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} packages differ from the workspace's Cargo.lock; move each with \
         `cargo update --manifest-path <its Cargo.toml> -p <name>@<version> --precise <pinned>`:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

fn registry_versions(lockfile: &Path) -> BTreeMap<String, BTreeSet<String>> {
    let text = fs::read_to_string(lockfile).unwrap();
    let lock: toml::Table = text.parse().unwrap();
    let mut versions = BTreeMap::<String, BTreeSet<String>>::new();
    for package in lock["package"].as_array().unwrap() {
        if package.get("source").is_some() {
            versions
                .entry(package["name"].as_str().unwrap().to_owned())
                .or_default()
                .insert(package["version"].as_str().unwrap().to_owned());
        }
    }
    versions
}
