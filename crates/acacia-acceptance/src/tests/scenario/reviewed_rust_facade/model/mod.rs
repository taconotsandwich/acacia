use std::{fs, path::Path};

use serde_json::json;
use tempfile::TempDir;

use super::CargoMetadata;

mod normal_features;

#[test]
fn dimension_closure_resolves_facade_features_to_differently_named_crates() {
    let metadata = CargoMetadata::parse(
        serde_json::to_vec(&json!({
            "packages": [
                package(
                    "probe",
                    "acacia-rust-facade-probe",
                    Path::new("/probe/Cargo.toml"),
                    ["acacia"],
                    [Path::new("/probe/src/lib.rs")],
                ),
                package_with_features(
                    "facade",
                    "acacia",
                    Path::new("/acacia/Cargo.toml"),
                    ["acacia-render", "acacia-render2d", "acacia-render3d"],
                    [Path::new("/acacia/src/lib.rs")],
                    json!({
                        "acacia-rendering": ["dep:acacia-render"],
                        "acacia-rendering2d": ["acacia-rendering", "dep:acacia-render2d"],
                        "acacia-rendering3d": ["acacia-rendering", "dep:acacia-render3d"],
                    }),
                ),
                package(
                    "render",
                    "acacia-render",
                    Path::new("/render/Cargo.toml"),
                    [],
                    [Path::new("/render/src/lib.rs")],
                ),
                package(
                    "render2d",
                    "acacia-render2d",
                    Path::new("/render2d/Cargo.toml"),
                    [],
                    [Path::new("/render2d/src/lib.rs")],
                ),
                package(
                    "render3d",
                    "acacia-render3d",
                    Path::new("/render3d/Cargo.toml"),
                    [],
                    [Path::new("/render3d/src/lib.rs")],
                ),
            ],
            "resolve": {
                "root": "probe",
                "nodes": [
                    node("probe", ["facade"], []),
                    node("facade", ["render", "render2d"], [
                        "acacia-rendering",
                        "acacia-rendering2d",
                    ]),
                    node("render", [], []),
                    node("render2d", [], []),
                    node("render3d", [], []),
                ]
            }
        }))
        .unwrap()
        .as_slice(),
    )
    .unwrap();

    metadata
        .require_dimension_closure(
            &std::collections::BTreeSet::from(["acacia-rendering2d".to_owned()]),
            &std::collections::BTreeSet::from(["acacia-rendering3d".to_owned()]),
        )
        .unwrap();
}

struct ProvenanceFixture {
    _root: TempDir,
    crates_root: std::path::PathBuf,
    probe_manifest: std::path::PathBuf,
    probe_source: std::path::PathBuf,
    facade_manifest: std::path::PathBuf,
    facade_source: std::path::PathBuf,
    runtime_manifest: std::path::PathBuf,
    runtime_source: std::path::PathBuf,
    runtime_build_script: std::path::PathBuf,
}

impl ProvenanceFixture {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        let crates_root = root.path().join("repository/crates");
        let probe_manifest = root.path().join("probe/Cargo.toml");
        let facade_manifest = crates_root.join("acacia/Cargo.toml");
        let runtime_manifest = crates_root.join("acacia-render/Cargo.toml");
        let probe_source = write_crate(&probe_manifest);
        let facade_source = write_crate(&facade_manifest);
        let runtime_source = write_crate(&runtime_manifest);
        let runtime_build_script = runtime_manifest.parent().unwrap().join("build.rs");
        write_source(&runtime_build_script);
        Self {
            crates_root: crates_root.canonicalize().unwrap(),
            probe_manifest,
            probe_source,
            facade_manifest,
            facade_source,
            runtime_manifest,
            runtime_source,
            runtime_build_script,
            _root: root,
        }
    }

    fn metadata(&self, build_manifest: &Path, build_source: &Path) -> CargoMetadata {
        CargoMetadata::parse(
            serde_json::to_vec(&json!({
                "packages": [
                    package("probe", "acacia-rust-facade-probe", &self.probe_manifest, ["acacia"], [&self.probe_source]),
                    package("facade", "acacia", &self.facade_manifest, ["acacia-rendering"], [&self.facade_source]),
                    package("runtime", "acacia-render", &self.runtime_manifest, ["acacia-build-helper"], [&self.runtime_source, &self.runtime_build_script]),
                    package("build", "acacia-build-helper", build_manifest, [], [build_source]),
                ],
                "resolve": {
                    "root": "probe",
                    "nodes": [
                        node_with_kinds("probe", [("facade", json!(null))]),
                        node_with_kinds("facade", [("runtime", json!(null))]),
                        node_with_kinds("runtime", [("build", json!("build"))]),
                        node_with_kinds("build", []),
                    ]
                }
            }))
            .unwrap()
            .as_slice(),
        )
        .unwrap()
    }
}

#[test]
fn compilation_closure_accepts_repository_owned_runtime_and_build_packages() {
    let fixture = ProvenanceFixture::new();
    let build_manifest = fixture.crates_root.join("acacia-build-helper/Cargo.toml");
    let build_source = write_crate(&build_manifest);

    fixture
        .metadata(&build_manifest, &build_source)
        .require_repository_first_party_provenance(&fixture.crates_root)
        .unwrap();
}

#[test]
fn compilation_closure_rejects_a_first_party_build_package_outside_the_repository() {
    let fixture = ProvenanceFixture::new();
    let build_manifest = fixture
        .crates_root
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("outside/acacia-build-helper/Cargo.toml");
    let build_source = write_crate(&build_manifest);

    let error = fixture
        .metadata(&build_manifest, &build_source)
        .require_repository_first_party_provenance(&fixture.crates_root)
        .unwrap_err();

    assert!(error.contains("acacia-build-helper"), "{error}");
    assert!(error.contains("engine-crate provenance"), "{error}");

    let build_manifest = fixture.crates_root.join("acacia-build-helper/Cargo.toml");
    write_crate(&build_manifest);
    let outside_source = fixture
        .crates_root
        .parent()
        .unwrap()
        .join("outside-target.rs");
    write_source(&outside_source);
    let error = fixture
        .metadata(&build_manifest, &outside_source)
        .require_repository_first_party_provenance(&fixture.crates_root)
        .unwrap_err();
    assert!(error.contains("target source"), "{error}");
}

fn package<const D: usize, const T: usize>(
    id: &str,
    name: &str,
    manifest_path: &Path,
    dependencies: [&str; D],
    targets: [&Path; T],
) -> serde_json::Value {
    package_with_features(id, name, manifest_path, dependencies, targets, json!({}))
}

fn package_with_features<const D: usize, const T: usize>(
    id: &str,
    name: &str,
    manifest_path: &Path,
    dependencies: [&str; D],
    targets: [&Path; T],
    features: serde_json::Value,
) -> serde_json::Value {
    let dependencies = dependencies
        .into_iter()
        .map(|dependency| {
            json!({
                "name": dependency,
                "kind": null,
                "optional": false,
                "rename": null,
                "features": [],
                "uses_default_features": true,
            })
        })
        .collect::<Vec<_>>();
    let targets = targets
        .into_iter()
        .map(|src_path| json!({ "src_path": src_path }))
        .collect::<Vec<_>>();
    json!({
        "id": id,
        "name": name,
        "manifest_path": manifest_path,
        "dependencies": dependencies,
        "features": features,
        "targets": targets,
    })
}

fn node<const D: usize, const F: usize>(
    id: &str,
    dependencies: [&str; D],
    features: [&str; F],
) -> serde_json::Value {
    let dependencies = dependencies.map(|package| (package, json!(null)));
    let mut node = node_with_kinds(id, dependencies);
    node["features"] = json!(features.into_iter().collect::<Vec<_>>());
    node
}

fn node_with_kinds<const N: usize>(
    id: &str,
    dependencies: [(&str, serde_json::Value); N],
) -> serde_json::Value {
    let dependencies = dependencies
        .into_iter()
        .map(|(package, kind)| {
            json!({
                "pkg": package,
                "dep_kinds": [{ "kind": kind }],
            })
        })
        .collect::<Vec<_>>();
    json!({
        "id": id,
        "deps": dependencies,
        "features": [],
    })
}

fn write_crate(path: &Path) -> std::path::PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        b"[package]\nname = \"fixture\"\nversion = \"0.0.0\"\n",
    )
    .unwrap();
    let source = path.parent().unwrap().join("src/lib.rs");
    write_source(&source);
    source
}

fn write_source(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"pub fn fixture() {}\n").unwrap();
}
