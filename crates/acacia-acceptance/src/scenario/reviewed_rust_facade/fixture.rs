use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use crate::scenario::{read_bounded_regular_file, ScenarioScope};

const TEXT_LIMIT: u64 = 512 * 1024;

#[derive(Debug)]
pub(super) struct MaterializedProbe {
    pub(super) source: String,
    reviewed_lock: ReviewedLockSnapshot,
}

impl MaterializedProbe {
    pub(super) const fn reviewed_lock(&self) -> &ReviewedLockSnapshot {
        &self.reviewed_lock
    }
}

pub(super) fn materialize(
    scope: &ScenarioScope,
    default_features: bool,
    features: &BTreeSet<String>,
    source_name: &str,
) -> Result<MaterializedProbe, String> {
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "Rust facade probe has no installed fixture workspace".to_owned())?;
    let reviewed_lock_path = workspace_lock_path()?;
    let reviewed_lock_bytes = read_bounded_regular_file(
        &reviewed_lock_path,
        TEXT_LIMIT,
        "reviewed workspace Cargo lockfile",
    )?;
    let reviewed_lock = parse_lockfile_bytes(
        &reviewed_lock_bytes,
        &reviewed_lock_path,
        "reviewed workspace Cargo lockfile",
    )?;
    let facade_root = facade_root()?;
    let template_path = workspace_root.join("Cargo.toml.template");
    let template = read_utf8(&template_path, "Rust facade Cargo manifest template")?;
    let feature_literal = features
        .iter()
        .map(|feature| format!("\"{feature}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let manifest = replace_once(
        replace_once(
            replace_once(
                template,
                "__ACACIA_PATH__",
                &toml_string_fragment(&facade_root)?,
            )?,
            "__DEFAULT_FEATURES__",
            if default_features { "true" } else { "false" },
        )?,
        "__FEATURES__",
        &feature_literal,
    )?;
    if manifest.contains("__ACACIA_PATH__")
        || manifest.contains("__DEFAULT_FEATURES__")
        || manifest.contains("__FEATURES__")
    {
        return Err("Rust facade Cargo manifest retained an unresolved template marker".to_owned());
    }

    let source_path = workspace_root.join("probes").join(source_name);
    let source = read_utf8(&source_path, "reviewed Rust facade probe source")?;
    let manifest_path = workspace_root.join("Cargo.toml");
    let lock_path = workspace_root.join("Cargo.lock");
    let source_root = workspace_root.join("src");
    let main_path = source_root.join("main.rs");
    require_absent(&manifest_path, "materialized Rust facade manifest")?;
    require_absent(&lock_path, "materialized Rust facade lockfile")?;
    require_absent(&source_root, "materialized Rust facade source directory")?;
    fs::create_dir(&source_root).map_err(|error| {
        format!(
            "create Rust facade source directory {}: {error}",
            source_root.display()
        )
    })?;
    fs::write(&manifest_path, manifest).map_err(|error| {
        format!(
            "write materialized Rust facade manifest {}: {error}",
            manifest_path.display()
        )
    })?;
    fs::write(&lock_path, reviewed_lock_bytes).map_err(|error| {
        format!(
            "write materialized Rust facade lockfile {}: {error}",
            lock_path.display()
        )
    })?;
    fs::write(&main_path, source.as_bytes()).map_err(|error| {
        format!(
            "write materialized Rust facade probe {}: {error}",
            main_path.display()
        )
    })?;
    Ok(MaterializedProbe {
        source,
        reviewed_lock,
    })
}

pub(super) fn validate_resolved_lock(
    scope: &ScenarioScope,
    reviewed: &ReviewedLockSnapshot,
) -> Result<(), String> {
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "Rust facade probe has no installed fixture workspace".to_owned())?;
    let resolved_path = workspace_root.join("Cargo.lock");
    let resolved = parse_lockfile(&resolved_path, "resolved Rust facade Cargo lockfile")?;
    validate_lock_graph(&resolved, reviewed)
}

fn validate_lock_graph(
    resolved: &ReviewedLockSnapshot,
    reviewed: &ReviewedLockSnapshot,
) -> Result<(), String> {
    if resolved.version != reviewed.version {
        return Err(format!(
            "resolved Rust facade lock version {} differs from reviewed workspace lock version {}",
            resolved.version, reviewed.version
        ));
    }

    let mut probe_count = 0_usize;
    for package in &resolved.packages {
        if is_exact_probe_package(package) {
            probe_count += 1;
        } else if !has_reviewed_package_identity(package, &reviewed.packages) {
            let name = package
                .get("name")
                .and_then(toml::Value::as_str)
                .unwrap_or("<unnamed>");
            let version = package
                .get("version")
                .and_then(toml::Value::as_str)
                .unwrap_or("<unversioned>");
            return Err(format!(
                "resolved Rust facade package `{name} {version}` is absent from the reviewed workspace lock graph"
            ));
        }
    }
    if probe_count != 1 {
        return Err(format!(
            "resolved Rust facade lock contains {probe_count} exact probe package entries, expected 1"
        ));
    }
    Ok(())
}

fn has_reviewed_package_identity(resolved: &toml::Value, reviewed: &[toml::Value]) -> bool {
    let Some(resolved) = resolved.as_table() else {
        return false;
    };
    if resolved.keys().any(|key| {
        !matches!(
            key.as_str(),
            "name" | "version" | "source" | "checksum" | "dependencies"
        )
    }) {
        return false;
    }
    reviewed.iter().any(|candidate| {
        let Some(candidate) = candidate.as_table() else {
            return false;
        };
        ["name", "version", "source", "checksum"]
            .iter()
            .all(|key| resolved.get(*key) == candidate.get(*key))
    })
}

#[derive(Debug)]
pub(super) struct ReviewedLockSnapshot {
    version: i64,
    packages: Vec<toml::Value>,
}

fn parse_lockfile(path: &Path, label: &str) -> Result<ReviewedLockSnapshot, String> {
    let bytes = read_bounded_regular_file(path, TEXT_LIMIT, label)?;
    parse_lockfile_bytes(&bytes, path, label)
}

fn parse_lockfile_bytes(
    bytes: &[u8],
    path: &Path,
    label: &str,
) -> Result<ReviewedLockSnapshot, String> {
    let source = std::str::from_utf8(bytes)
        .map_err(|error| format!("{label} {} was not UTF-8: {error}", path.display()))?;
    let document = toml::from_str::<toml::Value>(source)
        .map_err(|error| format!("parse {label} {}: {error}", path.display()))?;
    let version = document
        .get("version")
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| format!("{label} {} has no integer version", path.display()))?;
    let packages = document
        .get("package")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| format!("{label} {} has no package array", path.display()))?
        .clone();
    Ok(ReviewedLockSnapshot { version, packages })
}

fn is_exact_probe_package(package: &toml::Value) -> bool {
    let Some(table) = package.as_table() else {
        return false;
    };
    table.len() == 3
        && table.get("name").and_then(toml::Value::as_str) == Some("acacia-rust-facade-probe")
        && table.get("version").and_then(toml::Value::as_str) == Some("0.0.0")
        && table
            .get("dependencies")
            .and_then(toml::Value::as_array)
            .is_some_and(|dependencies| {
                dependencies.as_slice() == [toml::Value::String("acacia".to_owned())]
            })
}

pub(super) fn parse_feature_set(value: &str) -> Result<BTreeSet<String>, String> {
    let mut features = BTreeSet::new();
    for feature in value.split(',').map(str::trim) {
        if feature.is_empty()
            || !feature.starts_with("acacia-")
            || !feature
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(format!(
                "malformed facade feature `{feature}` in reviewed step value `{value}`"
            ));
        }
        if !features.insert(feature.to_owned()) {
            return Err(format!(
                "facade feature `{feature}` appeared more than once in reviewed step value `{value}`"
            ));
        }
    }
    Ok(features)
}

pub(super) fn require_imports_only_acacia(source: &str) -> Result<(), String> {
    let mut imports = 0_usize;
    let mut invalid = Vec::new();
    for line in source.lines().map(str::trim) {
        if line.starts_with("extern crate ") {
            invalid.push(line.to_owned());
        }
        if line.starts_with("use ") {
            imports += 1;
            if !line.starts_with("use acacia::") {
                invalid.push(line.to_owned());
            }
        }
    }
    if imports == 0 {
        return Err("reviewed Rust facade probe declared no imports".to_owned());
    }
    if invalid.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "reviewed probe bypassed the acacia facade with imports {invalid:?}"
        ))
    }
}

pub(super) fn crates_root() -> Result<PathBuf, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .ok_or_else(|| "acacia-acceptance manifest directory has no crates parent".to_owned())?;
    fs::canonicalize(root).map_err(|error| {
        format!(
            "canonicalize Acacia crates root {}: {error}",
            root.display()
        )
    })
}

pub(super) fn declared_facade_features() -> Result<BTreeSet<String>, String> {
    let path = facade_root()?.join("Cargo.toml");
    let source = read_utf8(&path, "acacia facade manifest")?;
    let manifest = toml::from_str::<toml::Value>(&source)
        .map_err(|error| format!("parse acacia facade manifest {}: {error}", path.display()))?;
    let table = manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "acacia facade manifest has no [features] table".to_owned())?;
    Ok(table
        .keys()
        .filter(|feature| feature.starts_with("acacia-"))
        .cloned()
        .collect())
}

pub(super) fn facade_owned_declaration_count() -> Result<u64, String> {
    let path = facade_root()?.join("src/lib.rs");
    let source = read_utf8(&path, "acacia facade library source")?;
    let prefixes = [
        "const ",
        "enum ",
        "fn ",
        "impl ",
        "macro_rules! ",
        "pub const ",
        "pub enum ",
        "pub fn ",
        "pub static ",
        "pub struct ",
        "pub trait ",
        "pub union ",
        "static ",
        "struct ",
        "trait ",
        "union ",
    ];
    Ok(source
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.starts_with("//") && prefixes.iter().any(|prefix| line.starts_with(prefix))
        })
        .count() as u64)
}

fn facade_root() -> Result<PathBuf, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia");
    let root = fs::canonicalize(&root).map_err(|error| {
        format!(
            "canonicalize acacia facade crate root {}: {error}",
            root.display()
        )
    })?;
    if !root.join("Cargo.toml").is_file() || !root.join("src/lib.rs").is_file() {
        return Err(format!(
            "acacia facade crate root {} lacks Cargo.toml or src/lib.rs",
            root.display()
        ));
    }
    Ok(root)
}

fn workspace_lock_path() -> Result<PathBuf, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "acacia-acceptance manifest directory has no workspace root".to_owned())?;
    let lock = workspace_root.join("Cargo.lock");
    let metadata = lock.symlink_metadata().map_err(|error| {
        format!(
            "inspect reviewed workspace lock {}: {error}",
            lock.display()
        )
    })?;
    if !metadata.file_type().is_file() {
        return Err(format!(
            "reviewed workspace lock {} is not a real file",
            lock.display()
        ));
    }
    let canonical = fs::canonicalize(&lock).map_err(|error| {
        format!(
            "canonicalize reviewed workspace lock {}: {error}",
            lock.display()
        )
    })?;
    Ok(canonical)
}

fn read_utf8(path: &Path, label: &str) -> Result<String, String> {
    let bytes = read_bounded_regular_file(path, TEXT_LIMIT, label)?;
    String::from_utf8(bytes)
        .map_err(|error| format!("{label} {} was not UTF-8: {error}", path.display()))
}

fn replace_once(source: String, marker: &str, replacement: &str) -> Result<String, String> {
    let count = source.match_indices(marker).count();
    if count != 1 {
        return Err(format!(
            "Rust facade manifest template contained marker `{marker}` {count} times, expected once"
        ));
    }
    Ok(source.replacen(marker, replacement, 1))
}

fn toml_string_fragment(path: &Path) -> Result<String, String> {
    let value = path
        .to_str()
        .ok_or_else(|| format!("acacia facade path {} is not UTF-8", path.display()))?;
    Ok(value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn require_absent(path: &Path, label: &str) -> Result<(), String> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("inspect {label} {}: {error}", path.display())),
        Ok(_) => Err(format!("{label} {} already exists", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materialized_lock_snapshot_remains_authority_when_workspace_lock_moves() {
        let reviewed = parse_lockfile_bytes(
            b"version = 4\n[[package]]\nname = \"acacia-core\"\nversion = \"0.1.0\"\n",
            Path::new("/reviewed/Cargo.lock"),
            "reviewed lock",
        )
        .unwrap();
        let resolved = parse_lockfile_bytes(
            b"version = 4\n[[package]]\nname = \"acacia-rust-facade-probe\"\nversion = \"0.0.0\"\ndependencies = [\"acacia\"]\n[[package]]\nname = \"acacia-core\"\nversion = \"0.1.0\"\n",
            Path::new("/fixture/Cargo.lock"),
            "resolved lock",
        )
        .unwrap();
        let moved_workspace_lock = parse_lockfile_bytes(
            b"version = 4\n[[package]]\nname = \"acacia-core\"\nversion = \"9.9.9\"\n",
            Path::new("/reviewed/Cargo.lock"),
            "moved reviewed lock",
        )
        .unwrap();

        validate_lock_graph(&resolved, &reviewed).unwrap();
        assert!(validate_lock_graph(&resolved, &moved_workspace_lock)
            .unwrap_err()
            .contains("absent from the reviewed workspace lock graph"));
    }
}
