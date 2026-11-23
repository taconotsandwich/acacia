use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::Value;
use sha2::{Digest, Sha256};

#[cfg(feature = "acacia-rendering")]
use super::{
    build::{CargoLockSnapshot, assert_dependency_slices, build_cli, build_product},
    support::{copy_dir_recursive, fixture_root},
};

pub(super) struct PreparedProducts {
    pub(super) root: PathBuf,
    pub(super) client: PathBuf,
    pub(super) server: PathBuf,
}

/// Builds the products after playing the project on the linked GPU, which
/// needs the rendering package.
#[cfg(feature = "acacia-rendering")]
pub(super) fn prepare(workspace: &Path, destination: &Path) -> PreparedProducts {
    fs::create_dir_all(destination).expect("create prepared network directory");
    let destination = destination
        .canonicalize()
        .expect("canonical network artifact directory");
    assert!(
        !destination.join("manifest.json").exists(),
        "network manifest already exists"
    );
    let build_stage = tempfile::Builder::new()
        .prefix("prepare-")
        .tempdir_in(&destination)
        .expect("create network product preparation directory");
    let project = build_stage.path().join("project");
    copy_dir_recursive(&fixture_root("backend-conformance"), &project);
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
    let lock = CargoLockSnapshot::capture(workspace);
    build_cli(workspace, &lock);
    build_product(workspace, &project, false, &lock);
    build_product(workspace, &project, true, &lock);
    let client_build = project.join("builds/x86_64-unknown-linux-gnu/dev");
    let server_build = client_build.join("server");
    assert_dependency_slices(workspace, &client_build, &server_build, &lock);
    lock.assert_unchanged();
    for (name, source) in [("client", &client_build), ("server", &server_build)] {
        copy_product(
            &source.join("linked"),
            &destination.join("products").join(name),
        );
        let receipt = destination.join("receipts").join(name);
        fs::create_dir_all(&receipt).expect("create retained network receipt directory");
        fs::copy(
            source.join("runtime-build.toml"),
            receipt.join("runtime-build.toml"),
        )
        .expect("retain network runtime build receipt");
    }
    let files = retained_files(&destination);
    let manifest = serde_json::json!({
        "version": 1,
        "client": "products/client/backend-conformance",
        "server": "products/server/backend-conformanceServer",
        "cargo_lock_sha256": hash_file(&workspace.join("Cargo.lock")),
        "files": files,
    });
    let pending = destination.join("manifest.pending");
    fs::write(
        &pending,
        serde_json::to_vec_pretty(&manifest).expect("encode network manifest"),
    )
    .expect("write network manifest");
    fs::rename(pending, destination.join("manifest.json")).expect("publish network manifest");
    drop(build_stage);
    load(&destination)
}

pub(super) fn load(destination: &Path) -> PreparedProducts {
    let root = destination
        .canonicalize()
        .expect("canonical prepared network directory");
    let manifest: Value = serde_json::from_slice(
        &fs::read(root.join("manifest.json"))
            .expect("network products were not prepared; run bench build first"),
    )
    .expect("parse prepared network manifest");
    assert_eq!(
        manifest["version"].as_u64(),
        Some(1),
        "unsupported network manifest"
    );
    let files = retained_files(&root);
    assert!(
        !files.is_empty(),
        "prepared network manifest has no products"
    );
    assert_eq!(
        serde_json::to_value(files).unwrap(),
        manifest["files"],
        "prepared network files changed; run bench build again"
    );
    let product = |field: &str| {
        let relative = manifest[field]
            .as_str()
            .expect("network product path missing");
        assert!(
            Path::new(relative)
                .components()
                .all(|component| matches!(component, std::path::Component::Normal(_))),
            "invalid prepared product path"
        );
        let path = root
            .join(relative)
            .canonicalize()
            .expect("prepared network product missing");
        assert!(
            path.starts_with(&root),
            "network product escapes prepared directory"
        );
        assert!(path.is_file(), "network product is not a file");
        path
    };
    let client = product("client");
    let server = product("server");
    assert_ne!(client, server, "client and server products must differ");
    PreparedProducts {
        root,
        client,
        server,
    }
}

#[cfg(feature = "acacia-rendering")]
fn copy_product(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("create retained network product directory");
    for entry in fs::read_dir(source).expect("read linked network product") {
        let entry = entry.expect("read linked product entry");
        let source = entry.path();
        let destination = destination.join(entry.file_name());
        if source.is_dir() {
            copy_product(&source, &destination);
        } else {
            fs::copy(&source, &destination).expect("retain linked network product file");
        }
    }
}

fn retained_files(root: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for directory in ["products", "receipts"] {
        let directory = root.join(directory);
        assert!(
            !fs::symlink_metadata(&directory)
                .expect("prepared network directory missing")
                .file_type()
                .is_symlink(),
            "prepared network directories cannot be symlinks"
        );
        collect_files(root, &directory, &mut files);
    }
    files
}

fn collect_files(root: &Path, directory: &Path, files: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(directory).expect("prepared network directory missing") {
        let entry = entry.expect("read prepared network file");
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).expect("read prepared network metadata");
        assert!(
            !metadata.file_type().is_symlink(),
            "prepared network artifacts cannot contain symlinks"
        );
        if metadata.is_dir() {
            collect_files(root, &path, files);
        } else {
            let key = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .expect("UTF-8 artifact path")
                .replace('\\', "/");
            files.insert(key, hash_file(&path));
        }
    }
}

fn hash_file(path: &Path) -> String {
    let mut file = fs::File::open(path).expect("open network artifact for fingerprinting");
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .expect("fingerprint network artifact");
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
