use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path},
};

use acacia_validation::EvidenceDigest;

use super::inventory::{
    next_inventory_depth, read_bounded_artifact_file, require_inventory_depth, InventoryBudget,
    InventoryLimits, REVIEWED_INVENTORY_LIMITS,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct ReviewedLockEntry {
    pub name: String,
    pub version: String,
    pub source: String,
    pub commit: String,
    pub dependencies: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ProjectTreeEntry {
    Directory,
    File {
        byte_length: u64,
        digest: EvidenceDigest,
    },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::scenario) struct ProjectTreeSnapshot {
    entries: BTreeMap<String, ProjectTreeEntry>,
}

pub(in crate::scenario) fn render_reviewed_lock(
    entries: &[ReviewedLockEntry],
) -> Result<String, String> {
    let mut previous_name: Option<&str> = None;
    let mut rendered = "version = 1\n".to_owned();
    for entry in entries {
        if entry.name.is_empty() {
            return Err("reviewed lock entry has an empty package name".to_owned());
        }
        if previous_name.is_some_and(|previous| previous >= entry.name.as_str()) {
            return Err(format!(
                "reviewed lock package `{}` is duplicated or not strictly sorted",
                entry.name
            ));
        }
        if entry
            .dependencies
            .windows(2)
            .any(|pair| pair[0].as_str() >= pair[1].as_str())
        {
            return Err(format!(
                "reviewed lock dependencies for `{}` are duplicated or not strictly sorted",
                entry.name
            ));
        }
        previous_name = Some(&entry.name);
        rendered.push_str("\n[[package]]\n");
        push_assignment(&mut rendered, "name", &entry.name);
        push_assignment(&mut rendered, "version", &entry.version);
        push_assignment(&mut rendered, "source", &entry.source);
        push_assignment(&mut rendered, "commit", &entry.commit);
        rendered.push_str("dependencies = [");
        for (index, dependency) in entry.dependencies.iter().enumerate() {
            if index != 0 {
                rendered.push_str(", ");
            }
            rendered.push('"');
            push_toml_basic_string(&mut rendered, dependency);
            rendered.push('"');
        }
        rendered.push_str("]\n");
    }
    Ok(rendered)
}

pub(in crate::scenario) fn capture_project_tree(
    root: &Path,
) -> Result<ProjectTreeSnapshot, String> {
    capture_project_tree_with_limits(root, REVIEWED_INVENTORY_LIMITS)
}

fn capture_project_tree_with_limits(
    root: &Path,
    limits: InventoryLimits,
) -> Result<ProjectTreeSnapshot, String> {
    let root_metadata = fs::symlink_metadata(root)
        .map_err(|error| format!("inspect package project tree root: {error}"))?;
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err(format!(
            "package project tree root `{}` is not one real directory",
            root.display()
        ));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("canonicalize package project tree: {error}"))?;
    if canonical_root != root {
        return Err(format!(
            "package project tree root `{}` is not canonical `{}`",
            root.display(),
            canonical_root.display()
        ));
    }
    let mut snapshot = ProjectTreeSnapshot::default();
    let mut budget = InventoryBudget::default();
    collect_project_tree(
        &canonical_root,
        &canonical_root,
        0,
        limits,
        &mut budget,
        &mut snapshot,
    )?;
    Ok(snapshot)
}

pub(in crate::scenario) fn validate_publication_delta(
    before: &ProjectTreeSnapshot,
    after: &ProjectTreeSnapshot,
    expected_roots: &[&str],
) -> Result<BTreeSet<String>, String> {
    let expected = expected_roots
        .iter()
        .map(|root| validate_output_root(root).map(str::to_owned))
        .collect::<Result<BTreeSet<_>, _>>()?;
    if expected.len() != expected_roots.len() {
        return Err("reviewed publication roots contain a duplicate".to_owned());
    }
    for root in &expected {
        if before.contains_root(root) {
            return Err(format!(
                "reviewed publication root `{root}` existed before package installation"
            ));
        }
    }

    let all_paths = before
        .entries
        .keys()
        .chain(after.entries.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut observed = BTreeSet::new();
    let mut forbidden = Vec::new();
    for path in all_paths {
        if before.entries.get(&path) == after.entries.get(&path) {
            continue;
        }
        let root = top_level_root(&path)?;
        if expected.contains(root) {
            observed.insert(root.to_owned());
        } else {
            forbidden.push(path);
        }
    }
    if !forbidden.is_empty() {
        return Err(format!(
            "package installation changed source/input paths outside reviewed outputs: {forbidden:?}"
        ));
    }
    if observed != expected {
        return Err(format!(
            "package publication roots differ: expected {expected:?}, observed {observed:?}"
        ));
    }
    Ok(observed)
}

pub(in crate::scenario) fn validate_no_publication(
    before: &ProjectTreeSnapshot,
    after: &ProjectTreeSnapshot,
    reviewed_output_roots: &[&str],
) -> Result<BTreeSet<String>, String> {
    let observed = validate_publication_delta(before, after, &[])?;
    for root in reviewed_output_roots {
        let root = validate_output_root(root)?;
        if before.contains_root(root) || after.contains_root(root) {
            return Err(format!(
                "rejected package operation retained publication root `{root}`"
            ));
        }
    }
    Ok(observed)
}

fn collect_project_tree(
    root: &Path,
    directory: &Path,
    depth_below_root: usize,
    limits: InventoryLimits,
    budget: &mut InventoryBudget,
    snapshot: &mut ProjectTreeSnapshot,
) -> Result<(), String> {
    require_inventory_depth(depth_below_root, limits)?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("read package project tree {}: {error}", directory.display()))?
    {
        budget.encounter_entry(limits)?;
        entries.push(entry.map_err(|error| format!("read package project tree entry: {error}"))?);
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("inspect package project path {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "package project tree contains symlink {}",
                path.display()
            ));
        }
        let relative = normalized_relative(root, &path)?;
        if metadata.is_dir() {
            insert_tree_entry(snapshot, relative, ProjectTreeEntry::Directory)?;
            collect_project_tree(
                root,
                &path,
                next_inventory_depth(depth_below_root)?,
                limits,
                budget,
                snapshot,
            )?;
        } else if metadata.is_file() {
            budget.include_regular_file(metadata.len(), limits)?;
            let bytes = read_bounded_artifact_file(&path, Some(metadata.len()))?;
            insert_tree_entry(
                snapshot,
                relative,
                ProjectTreeEntry::File {
                    byte_length: bytes.len() as u64,
                    digest: EvidenceDigest::from_bytes(&bytes),
                },
            )?;
        } else {
            return Err(format!(
                "package project tree contains non-file path {}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn insert_tree_entry(
    snapshot: &mut ProjectTreeSnapshot,
    path: String,
    entry: ProjectTreeEntry,
) -> Result<(), String> {
    if snapshot.entries.insert(path.clone(), entry).is_some() {
        return Err(format!("package project tree repeats path `{path}`"));
    }
    Ok(())
}

fn normalized_relative(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path.strip_prefix(root).map_err(|_| {
        format!(
            "package project path {} escapes {}",
            path.display(),
            root.display()
        )
    })?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return Err(format!(
                "package project path {} is not strictly relative",
                path.display()
            ));
        };
        parts.push(
            part.to_str()
                .ok_or_else(|| {
                    format!("package project path {} is not valid UTF-8", path.display())
                })?
                .to_owned(),
        );
    }
    if parts.is_empty() {
        return Err("package project entry path must not be empty".to_owned());
    }
    Ok(parts.join("/"))
}

fn validate_output_root(root: &str) -> Result<&str, String> {
    if root.is_empty() || root.contains('/') || root.contains('\\') || root == "." || root == ".." {
        return Err(format!(
            "reviewed publication root `{root}` is not one top-level path"
        ));
    }
    Ok(root)
}

fn top_level_root(path: &str) -> Result<&str, String> {
    let root = path
        .split('/')
        .next()
        .ok_or_else(|| "package project path has no top-level root".to_owned())?;
    validate_output_root(root)
}

fn push_assignment(rendered: &mut String, key: &str, value: &str) {
    rendered.push_str(key);
    rendered.push_str(" = \"");
    push_toml_basic_string(rendered, value);
    rendered.push_str("\"\n");
}

fn push_toml_basic_string(rendered: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '"' => rendered.push_str("\\\""),
            '\\' => rendered.push_str("\\\\"),
            '\u{0008}' => rendered.push_str("\\b"),
            '\t' => rendered.push_str("\\t"),
            '\n' => rendered.push_str("\\n"),
            '\u{000C}' => rendered.push_str("\\f"),
            '\r' => rendered.push_str("\\r"),
            character if character.is_control() && u32::from(character) <= 0xFFFF => {
                rendered.push_str(&format!("\\u{:04X}", u32::from(character)));
            }
            character if character.is_control() => {
                rendered.push_str(&format!("\\U{:08X}", u32::from(character)));
            }
            character => rendered.push(character),
        }
    }
}

impl ProjectTreeSnapshot {
    fn contains_root(&self, root: &str) -> bool {
        self.entries
            .keys()
            .any(|path| path == root || path.starts_with(&format!("{root}/")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(bytes: &[u8]) -> ProjectTreeEntry {
        ProjectTreeEntry::File {
            byte_length: bytes.len() as u64,
            digest: EvidenceDigest::from_bytes(bytes),
        }
    }

    fn snapshot(
        entries: impl IntoIterator<Item = (&'static str, ProjectTreeEntry)>,
    ) -> ProjectTreeSnapshot {
        ProjectTreeSnapshot {
            entries: entries
                .into_iter()
                .map(|(path, entry)| (path.to_owned(), entry))
                .collect(),
        }
    }

    #[test]
    fn reviewed_lock_renderer_uses_literal_v1_shape_and_escaping() {
        let rendered = render_reviewed_lock(&[ReviewedLockEntry {
            name: "alpha".to_owned(),
            version: "1.0.0".to_owned(),
            source: "git+C:\\registry\\\"alpha\"?tag=v1.0.0".to_owned(),
            commit: "0123456789abcdef".to_owned(),
            dependencies: vec!["shared".to_owned()],
        }])
        .expect("reviewed lock must render");
        assert_eq!(
            rendered,
            "version = 1\n\n[[package]]\nname = \"alpha\"\nversion = \"1.0.0\"\nsource = \"git+C:\\\\registry\\\\\\\"alpha\\\"?tag=v1.0.0\"\ncommit = \"0123456789abcdef\"\ndependencies = [\"shared\"]\n"
        );
    }

    #[test]
    fn reviewed_lock_renderer_rejects_unreviewed_ordering() {
        let entry = |name: &str| ReviewedLockEntry {
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            source: format!("git+registry/{name}?tag=v1.0.0"),
            commit: "0123456789abcdef".to_owned(),
            dependencies: Vec::new(),
        };
        let error = render_reviewed_lock(&[entry("beta"), entry("alpha")])
            .expect_err("noncanonical reviewed ordering must fail");
        assert!(error.contains("not strictly sorted"), "{error}");
    }

    #[test]
    fn publication_delta_rejects_unreviewed_source_mutation() {
        let before = snapshot([
            ("acacia.toml", file(b"before")),
            (".c11-local-registry", ProjectTreeEntry::Directory),
        ]);
        let after = snapshot([
            ("acacia.toml", file(b"after")),
            (".c11-local-registry", ProjectTreeEntry::Directory),
            ("packages.lock", file(b"version = 1\n")),
        ]);
        let error = validate_publication_delta(&before, &after, &["packages.lock"])
            .expect_err("source mutation must be rejected");
        assert!(error.contains("acacia.toml"), "{error}");
    }

    #[test]
    fn publication_delta_accepts_only_the_exact_reviewed_roots() {
        let before = snapshot([("acacia.toml", file(b"same"))]);
        let after = snapshot([
            ("acacia.toml", file(b"same")),
            ("packages.lock", file(b"version = 1\n")),
            (".acacia-packages", ProjectTreeEntry::Directory),
            (".acacia-packages/alpha", ProjectTreeEntry::Directory),
            (".acacia-packages/alpha/package.toml", file(b"[package]\n")),
        ]);
        assert_eq!(
            validate_publication_delta(&before, &after, &[".acacia-packages", "packages.lock"])
                .expect("reviewed roots must be accepted"),
            BTreeSet::from([".acacia-packages".to_owned(), "packages.lock".to_owned()])
        );
    }

    #[test]
    fn project_tree_capture_rejects_excess_entries_before_collection() {
        let root = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c"] {
            fs::write(root.path().join(name), b"x").unwrap();
        }
        let canonical = root.path().canonicalize().unwrap();
        let error = capture_project_tree_with_limits(
            &canonical,
            InventoryLimits {
                max_depth_below_root: 4,
                max_encountered_entries: 2,
                max_regular_file_bytes: 16,
            },
        )
        .unwrap_err();
        assert!(error.contains("encountered 3 entries"), "{error}");
    }

    #[test]
    fn project_tree_capture_rejects_deep_and_aggregate_oversized_trees() {
        let deep = tempfile::tempdir().unwrap();
        fs::create_dir(deep.path().join("a")).unwrap();
        fs::create_dir(deep.path().join("a/b")).unwrap();
        let deep_root = deep.path().canonicalize().unwrap();
        let depth_error = capture_project_tree_with_limits(
            &deep_root,
            InventoryLimits {
                max_depth_below_root: 1,
                max_encountered_entries: 8,
                max_regular_file_bytes: 16,
            },
        )
        .unwrap_err();
        assert!(depth_error.contains("depth 2"), "{depth_error}");

        let oversized = tempfile::tempdir().unwrap();
        fs::write(oversized.path().join("a"), b"abc").unwrap();
        fs::write(oversized.path().join("b"), b"def").unwrap();
        let oversized_root = oversized.path().canonicalize().unwrap();
        let byte_error = capture_project_tree_with_limits(
            &oversized_root,
            InventoryLimits {
                max_depth_below_root: 1,
                max_encountered_entries: 8,
                max_regular_file_bytes: 5,
            },
        )
        .unwrap_err();
        assert!(byte_error.contains("regular-file bytes 6"), "{byte_error}");
    }
}
