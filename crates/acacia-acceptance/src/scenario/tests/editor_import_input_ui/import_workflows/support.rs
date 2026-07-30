use std::{
    fs,
    ops::Deref,
    path::{Path, PathBuf},
};

use acacia_asset::{hash_file, ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_import::{HostPluginRole, ProjectImportService};
use base64::{engine::general_purpose::STANDARD, Engine as _};

use super::super::super::executable_artifacts::{ExecutableRole, RequiredExecutableArtifact};

const IMPORT_WORKER_ENV: &str = "ACACIA_IMPORT_FIXTURE_WORKER_PATH";
const FIXTURE_ROOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/c9_import_workflows"
);

pub(super) struct TestDirectory {
    path: PathBuf,
}

impl TestDirectory {
    pub(super) fn empty(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "acacia-c9-import-{label}-{}-{}",
            std::process::id(),
            AssetId::new()
        ));
        fs::create_dir(&path).expect("create isolated C9 directory");
        Self { path }
    }

    pub(super) fn project(label: &str, packages: &[&str]) -> Self {
        let directory = Self::empty(label);
        fs::create_dir(directory.path.join("assets")).expect("create project asset directory");
        let enabled = packages
            .iter()
            .map(|package| format!("\"{package}\""))
            .collect::<Vec<_>>()
            .join(", ");
        fs::write(
            directory.path.join("acacia.toml"),
            format!(
                "[project]\nname = \"c9-{label}\"\nversion = \"0.1.0\"\n\n\
                 [engine]\nversion = \"0.1.0\"\n\n\
                 [engine.packages]\nenabled = [{enabled}]\n"
            ),
        )
        .expect("write C9 project manifest");
        directory
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn assets(&self) -> PathBuf {
        self.path.join("assets")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        if self.path.exists() {
            fs::remove_dir_all(&self.path).unwrap_or_else(|error| {
                panic!(
                    "remove isolated C9 directory {}: {error}",
                    self.path.display()
                )
            });
        }
    }
}

pub(super) struct ReviewedWorkerService {
    service: Option<ProjectImportService>,
    executable: RequiredExecutableArtifact,
    finished: bool,
}

impl ReviewedWorkerService {
    pub(super) fn finish(mut self) {
        drop(self.service.take());
        self.executable
            .validate_unchanged()
            .expect("reviewed import worker must remain byte-for-byte unchanged");
        self.finished = true;
    }
}

impl Deref for ReviewedWorkerService {
    type Target = ProjectImportService;

    fn deref(&self) -> &Self::Target {
        self.service
            .as_ref()
            .expect("reviewed import service must remain open before finish")
    }
}

impl Drop for ReviewedWorkerService {
    fn drop(&mut self) {
        if !self.finished {
            drop(self.service.take());
        }
    }
}

pub(super) fn worker_service(project: &Path) -> ReviewedWorkerService {
    assert_eq!(
        ExecutableRole::ImportWorker.environment_variable(),
        IMPORT_WORKER_ENV
    );
    let executable = RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
        .expect("bind the exact C9 import worker executable");
    let service = ProjectImportService::open_with_worker(
        project,
        HostPluginRole::Client,
        &ImportTarget::default(),
        executable.canonical_path(),
    )
    .unwrap_or_else(|error| {
        panic!(
            "start exact C9 import worker {} for {}: {error}",
            executable.canonical_path().display(),
            project.display()
        )
    });
    ReviewedWorkerService {
        service: Some(service),
        executable,
        finished: false,
    }
}

pub(super) struct ReviewedModelSource {
    _root: TestDirectory,
    pub(super) gltf: PathBuf,
    pub(super) geometry: PathBuf,
    pub(super) texture: PathBuf,
}

pub(super) fn reviewed_model_source() -> ReviewedModelSource {
    let root = TestDirectory::empty("reviewed-gltf-source");
    let gltf = root.path.join("reviewed-textured.gltf");
    let geometry = root.path.join("reviewed-geometry.bin");
    let texture_dir = root.path.join("textures");
    let texture = texture_dir.join("reviewed-red.png");
    fs::create_dir(&texture_dir).expect("create reviewed texture directory");
    fs::write(&gltf, fixture_text("reviewed-textured.gltf")).expect("write reviewed glTF source");
    fs::write(&geometry, decode_hex(fixture_text("reviewed-geometry.hex")))
        .expect("write reviewed geometry");
    fs::write(
        &texture,
        decode_base64(fixture_text("reviewed-red.png.b64")),
    )
    .expect("write reviewed texture");
    ReviewedModelSource {
        _root: root,
        gltf,
        geometry,
        texture,
    }
}

pub(super) fn write_text_fixture(destination: &Path, name: &str) {
    fs::write(destination, fixture_text(name)).unwrap_or_else(|error| {
        panic!("write fixture {name} to {}: {error}", destination.display())
    });
}

pub(super) fn write_terrain_heightmap(destination: &Path) {
    fs::write(
        destination,
        decode_base64(fixture_text("terrain-height-5x5.png.b64")),
    )
    .unwrap_or_else(|error| panic!("write terrain heightmap {}: {error}", destination.display()));
}

fn fixture_text(name: &str) -> &'static str {
    match name {
        "reviewed-textured.gltf" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/reviewed-textured.gltf"
        )),
        "reviewed-geometry.hex" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/reviewed-geometry.hex"
        )),
        "reviewed-red.png.b64" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/reviewed-red.png.b64"
        )),
        "malformed.gltf" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/malformed.gltf"
        )),
        "missing-dependency.gltf" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/missing-dependency.gltf"
        )),
        "terrain-height-5x5.png.b64" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/terrain-height-5x5.png.b64"
        )),
        other => panic!("unknown C9 fixture {other} below {FIXTURE_ROOT}"),
    }
}

fn decode_base64(encoded: &str) -> Vec<u8> {
    STANDARD
        .decode(encoded.trim())
        .expect("reviewed base64 fixture must decode")
}

fn decode_hex(encoded: &str) -> Vec<u8> {
    let encoded = encoded.trim().as_bytes();
    assert!(
        encoded.len().is_multiple_of(2),
        "reviewed hex fixture must have complete bytes"
    );
    encoded
        .chunks_exact(2)
        .map(|pair| {
            let high = hex_nibble(pair[0]);
            let low = hex_nibble(pair[1]);
            (high << 4) | low
        })
        .collect()
}

fn hex_nibble(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        b'A'..=b'F' => value - b'A' + 10,
        _ => panic!("reviewed hex fixture contains a non-hex byte"),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PublicationProjection {
    generation: Option<Sha256Digest>,
    registry: String,
    manifest: Option<String>,
    filesystem: Vec<FilesystemEntry>,
}

impl PublicationProjection {
    pub(super) fn capture(project: &Path) -> Self {
        let store = ProjectImportStore::open(project).expect("project import store projection");
        let manifest = store
            .manifest(&ImportTarget::default())
            .map(|manifest| manifest.to_toml().expect("serialize projected manifest"));
        let mut filesystem = Vec::new();
        for relative in [
            Path::new(".acacia/imports/HEAD"),
            Path::new(".acacia/imports/objects"),
            Path::new(".acacia/imports/staging"),
            Path::new("assets/imported"),
        ] {
            project_tree(project, relative, &mut filesystem);
        }
        Self {
            generation: store.generation_sha256().cloned(),
            registry: store
                .registry()
                .to_toml()
                .expect("serialize projected registry"),
            manifest,
            filesystem,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FilesystemEntry {
    relative_path: String,
    kind: &'static str,
    digest_or_target: Option<String>,
}

fn project_tree(project: &Path, relative: &Path, output: &mut Vec<FilesystemEntry>) {
    let path = project.join(relative);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            output.push(FilesystemEntry {
                relative_path: path_text(relative),
                kind: "absent",
                digest_or_target: None,
            });
            return;
        }
        Err(error) => panic!("inspect publication path {}: {error}", path.display()),
    };
    if metadata.file_type().is_symlink() {
        output.push(FilesystemEntry {
            relative_path: path_text(relative),
            kind: "symlink",
            digest_or_target: Some(path_text(
                &fs::read_link(&path)
                    .unwrap_or_else(|error| panic!("read symlink {}: {error}", path.display())),
            )),
        });
        return;
    }
    if metadata.is_file() {
        output.push(FilesystemEntry {
            relative_path: path_text(relative),
            kind: "file",
            digest_or_target: Some(
                hash_file(&path)
                    .unwrap_or_else(|error| panic!("hash {}: {error}", path.display()))
                    .to_string(),
            ),
        });
        return;
    }
    assert!(
        metadata.is_dir(),
        "publication path {} has an unsupported file type",
        path.display()
    );
    output.push(FilesystemEntry {
        relative_path: path_text(relative),
        kind: "directory",
        digest_or_target: None,
    });
    let mut children = fs::read_dir(&path)
        .unwrap_or_else(|error| panic!("read publication directory {}: {error}", path.display()))
        .map(|entry| entry.expect("read publication entry"))
        .collect::<Vec<_>>();
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        project_tree(project, &relative.join(child.file_name()), output);
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
