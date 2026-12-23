use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, OnceLock},
};

use super::metadata::CargoMetadata;

#[derive(Clone, Copy)]
pub(super) enum CargoAction {
    Build,
    Run,
}

pub(super) struct FacadeExecution {
    pub(super) source: String,
    pub(super) metadata: CargoMetadata,
    pub(super) stdout: Vec<u8>,
}

pub(super) fn facade_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

pub(super) fn workspace_root() -> PathBuf {
    facade_root()
        .parent()
        .and_then(Path::parent)
        .expect("crates/acacia must live under workspace root")
        .to_path_buf()
}

pub(super) fn crates_root() -> PathBuf {
    workspace_root().join("crates")
}

pub(super) fn declared_facade_features() -> BTreeSet<String> {
    let manifest_text = fs::read_to_string(facade_root().join("Cargo.toml")).expect("read facade Cargo.toml");
    let manifest: toml::Value = toml::from_str(&manifest_text).expect("parse facade Cargo.toml");
    manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .expect("facade [features] table")
        .keys()
        .filter(|feature| feature.starts_with("acacia-"))
        .cloned()
        .collect()
}

pub(super) fn facade_owned_declaration_count() -> usize {
    let source = fs::read_to_string(facade_root().join("src/lib.rs")).expect("read facade src/lib.rs");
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
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//") && prefixes.iter().any(|prefix| line.starts_with(prefix)))
        .count()
}

pub(super) fn assert_imports_only_acacia(source: &str) {
    let mut imports = 0_usize;
    let mut invalid = Vec::new();
    for line in source.lines().map(str::trim) {
        if line.starts_with("extern crate ") {
            invalid.push(line);
        }
        if line.starts_with("use ") {
            imports += 1;
            if !line.starts_with("use acacia::") {
                invalid.push(line);
            }
        }
    }
    assert!(imports > 0, "probe declared no imports");
    assert!(invalid.is_empty(), "probe bypassed acacia facade: {invalid:?}");
}

pub(super) fn execute_probe(
    default_features: bool,
    features: &[&str],
    probe_name: &str,
    action: CargoAction,
) -> FacadeExecution {
    static CARGO_BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = CARGO_BUILD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let fixtures = facade_root().join("tests/fixtures/rust_facade");
    let stage = tempfile::tempdir().expect("create probe temp dir");
    let project_dir = stage.path().join("probe");
    let target_dir = stage.path().join("target");
    fs::create_dir_all(project_dir.join("src")).expect("create probe src dir");
    fs::create_dir_all(&target_dir).expect("create probe target dir");

    let facade_dir = fs::canonicalize(facade_root()).expect("canonicalize facade root");
    let facade_path_toml = facade_dir_toml_fragment(&facade_dir);
    let feature_literal = features
        .iter()
        .map(|feature| format!("\"{feature}\""))
        .collect::<Vec<_>>()
        .join(", ");

    let template = fs::read_to_string(fixtures.join("Cargo.toml.template")).expect("read Cargo.toml.template");
    let manifest = template
        .replacen("__ACACIA_PATH__", &facade_path_toml, 1)
        .replacen(
            "__DEFAULT_FEATURES__",
            if default_features { "true" } else { "false" },
            1,
        )
        .replacen("__FEATURES__", &feature_literal, 1);
    assert!(
        !manifest.contains("__ACACIA_PATH__")
            && !manifest.contains("__DEFAULT_FEATURES__")
            && !manifest.contains("__FEATURES__"),
        "unresolved template marker in probe manifest"
    );

    let source = fs::read_to_string(fixtures.join("probes").join(probe_name)).expect("read probe source");
    let workspace_lock_text =
        fs::read_to_string(workspace_root().join("Cargo.lock")).expect("read workspace Cargo.lock");
    let workspace_lock = parse_lock(&workspace_lock_text);

    fs::write(project_dir.join("Cargo.toml"), manifest).expect("write probe Cargo.toml");
    fs::write(project_dir.join("Cargo.lock"), &workspace_lock_text).expect("write probe Cargo.lock");
    fs::write(project_dir.join("src/main.rs"), source.as_bytes()).expect("write probe main.rs");
    // A probe's assets sit in the folder named after it and land beside its
    // `main.rs`, where the macros that read them look.
    let assets = fixtures.join("probes").join(Path::new(probe_name).with_extension(""));
    if assets.is_dir() {
        for entry in fs::read_dir(&assets).expect("read probe assets") {
            let path = entry.expect("read probe asset entry").path();
            let name = path.file_name().expect("probe asset name");
            fs::copy(&path, project_dir.join("src").join(name)).expect("copy probe asset");
        }
    }

    run_cargo(
        &project_dir,
        &target_dir,
        &["metadata", "--format-version=1", "--offline"],
    );

    let resolved_lock_text =
        fs::read_to_string(project_dir.join("Cargo.lock")).expect("read resolved probe Cargo.lock");
    let resolved_lock = parse_lock(&resolved_lock_text);
    validate_lock_graph(&resolved_lock, &workspace_lock);

    let metadata_bytes = run_cargo(
        &project_dir,
        &target_dir,
        &["metadata", "--format-version=1", "--offline", "--frozen"],
    );
    let metadata = CargoMetadata::parse(&metadata_bytes);
    metadata.assert_repository_first_party_provenance(&crates_root());

    let primary_args: &[&str] = match action {
        CargoAction::Build => &["build", "--quiet", "--offline", "--frozen"],
        CargoAction::Run => &["run", "--quiet", "--offline", "--frozen"],
    };
    let stdout = run_cargo(&project_dir, &target_dir, primary_args);

    FacadeExecution {
        source,
        metadata,
        stdout,
    }
}

fn run_cargo(project_dir: &Path, target_dir: &Path, args: &[&str]) -> Vec<u8> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .args(args)
        .arg("--manifest-path")
        .arg(project_dir.join("Cargo.toml"))
        .current_dir(project_dir)
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_TARGET_DIR", target_dir)
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("LLVM_PROFILE_FILE");

    let pkg_config = workspace_root().join(".config/cargo/pkg-config");
    if std::env::var_os("PKG_CONFIG_x86_64_unknown_linux_gnu").is_none() && pkg_config.is_file() {
        command.env("PKG_CONFIG_x86_64_unknown_linux_gnu", pkg_config);
    }

    let output = command.output().expect("spawn cargo");
    assert!(
        output.status.success(),
        "cargo {} failed ({}):\nstdout:\n{}\nstderr:\n{}",
        args.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn facade_dir_toml_fragment(path: &Path) -> String {
    let raw = path.to_str().expect("UTF-8 facade path");
    let trimmed = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    trimmed.replace('\\', "\\\\").replace('"', "\\\"")
}

struct LockSnapshot {
    version: i64,
    packages: Vec<toml::Value>,
}

fn parse_lock(source: &str) -> LockSnapshot {
    let doc: toml::Value = toml::from_str(source).expect("parse Cargo.lock");
    LockSnapshot {
        version: doc
            .get("version")
            .and_then(toml::Value::as_integer)
            .expect("Cargo.lock version"),
        packages: doc
            .get("package")
            .and_then(toml::Value::as_array)
            .expect("Cargo.lock package array")
            .clone(),
    }
}

fn validate_lock_graph(resolved: &LockSnapshot, reviewed: &LockSnapshot) {
    assert_eq!(
        resolved.version, reviewed.version,
        "resolved lockfile version diverged from workspace Cargo.lock"
    );
    let mut probe_count = 0_usize;
    for package in &resolved.packages {
        if is_exact_probe_package(package) {
            probe_count += 1;
        } else {
            assert!(
                has_reviewed_package_identity(package, &reviewed.packages),
                "resolved package {package:?} absent from workspace Cargo.lock"
            );
        }
    }
    assert_eq!(probe_count, 1, "expected 1 exact probe lock entry");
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
            .is_some_and(|deps| deps.as_slice() == [toml::Value::String("acacia".to_owned())])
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
        candidate.as_table().is_some_and(|candidate| {
            ["name", "version", "source", "checksum"]
                .iter()
                .all(|key| resolved.get(*key) == candidate.get(*key))
        })
    })
}
