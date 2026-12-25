use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use acacia_asset::{ImportTarget, ProjectImportStore, hash_file};
use acacia_core::{Aabb3D, AssetId};
use acacia_editor_protocol::jobs::JobStatus;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;

use super::{
    cli_support::{acacia_bin, decode_hex, recorded_job},
    command_output::{finished, run_cli, write_project},
    support,
};

const MODEL_KEY: &str = "project://assets/imported/reviewed-textured/reviewed-textured.gltf";
const TEXTURE_KEY: &str = "project://assets/imported/reviewed-textured/textures/reviewed-red.png";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportModelReport {
    source_path: PathBuf,
    staged_path: PathBuf,
    asset_id: AssetId,
    staged_dependencies: Vec<StagedDependency>,
    imported_texture_ids: Vec<AssetId>,
    duration_ms: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StagedDependency {
    reference: String,
    source_relative_path: PathBuf,
    source_path: PathBuf,
    staged_path: PathBuf,
    kind: StagedDependencyKind,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize)]
#[serde(rename_all = "camelCase")]
enum StagedDependencyKind {
    Auxiliary,
    Texture,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct DecodedMesh {
    base: DecodedMeshBody,
    lods: DecodedMeshLod,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct DecodedMeshBody {
    positions: Vec<[f32; 3]>,
    attributes: DecodedMeshVertex,
    uv_sets: Vec<Vec<[f32; 2]>>,
    colors: Vec<[f32; 4]>,
    tangents: Vec<[f32; 4]>,
    indices: Vec<u32>,
    bounds: Aabb3D,
}

#[allow(dead_code)]
#[derive(Deserialize)]
enum DecodedMeshVertex {
    Position,
    PositionNormal { normals: Vec<[f32; 3]> },
    PositionNormalUV { normals: Vec<[f32; 3]>, uvs: Vec<[f32; 2]> },
}

#[allow(dead_code)]
#[derive(Deserialize)]
enum DecodedMeshLod {
    None,
    Embedded(Vec<DecodedMeshLodLevel>),
    Reference(Vec<DecodedMeshLodReference>),
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct DecodedMeshLodLevel {
    mesh: DecodedMeshBody,
    screen_threshold: f32,
    source_vertices: Vec<u32>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct DecodedMeshLodReference {
    screen_threshold: f32,
    source_vertices: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct PublicationCounts {
    registry: u64,
    manifest: u64,
    objects: u64,
    imported_sources: u64,
    dependencies: u64,
    staging: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PublicationProjection {
    generation: Option<String>,
    registry: String,
    manifest: Option<String>,
    filesystem: Vec<FilesystemEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FilesystemEntry {
    relative_path: String,
    kind: &'static str,
    digest_or_target: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RejectedCase {
    UnsupportedExtension,
    MalformedGltf,
    MissingDependency,
}

impl RejectedCase {
    const ALL: [Self; 3] = [Self::UnsupportedExtension, Self::MalformedGltf, Self::MissingDependency];

    const fn id(self) -> &'static str {
        match self {
            Self::UnsupportedExtension => "unsupported-extension",
            Self::MalformedGltf => "malformed-gltf",
            Self::MissingDependency => "missing-dependency",
        }
    }

    const fn file_name(self) -> &'static str {
        match self {
            Self::UnsupportedExtension => "reviewed.unsupported",
            Self::MalformedGltf => "malformed.gltf",
            Self::MissingDependency => "missing-dependency.gltf",
        }
    }

    fn expected_error_snippets(self) -> &'static [&'static str] {
        match self {
            Self::UnsupportedExtension => &["expected a .fbx, .gltf, .glb, or .obj file"],
            Self::MalformedGltf => &["glTF parse error"],
            Self::MissingDependency => &["missing-reviewed-buffer.bin"],
        }
    }
}

#[test]
#[ignore = "Requires the staged acacia-import-worker fixture via ACACIA_IMPORT_FIXTURE_WORKER_PATH"]
fn textured_gltf_matches_hand_authored_import_projection() {
    support::stage_import_worker_beside(Path::new(acacia_bin()));

    let tempdir = tempfile::tempdir().expect("create import project tempdir");
    let project = tempdir.path().join("project");
    write_import_project(&project);

    let source_root = tempdir.path().join("reviewed-source");
    let texture_dir = source_root.join("textures");
    fs::create_dir_all(&texture_dir).expect("create reviewed-source/textures");
    let source_gltf = source_root.join("reviewed-textured.gltf");
    let source_geometry = source_root.join("reviewed-geometry.bin");
    let source_texture = texture_dir.join("reviewed-red.png");

    let fixtures = support::fixture_root("import_workflows");
    fs::copy(fixtures.join("reviewed-textured.gltf"), &source_gltf).expect("copy reviewed-textured.gltf");
    let geometry_hex = fs::read_to_string(fixtures.join("reviewed-geometry.hex")).expect("read reviewed-geometry.hex");
    fs::write(&source_geometry, decode_hex(&geometry_hex)).expect("write reviewed-geometry.bin");
    let png_b64 = fs::read_to_string(fixtures.join("reviewed-red.png.b64")).expect("read reviewed-red.png.b64");
    let png_bytes = STANDARD.decode(png_b64.trim()).expect("decode reviewed-red.png.b64");
    fs::write(&source_texture, png_bytes).expect("write reviewed-red.png");

    let output = run_acacia_import_source(&project, &source_gltf, "editor", true);
    assert!(
        output.status.success(),
        "acacia import failed ({}):\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let report: ImportModelReport = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "parse acacia import --json stdout: {error}\nstdout:\n{}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    assert!(report.duration_ms.is_finite() && report.duration_ms >= 0.0);

    validate_source_projection(&report, &source_gltf, &source_geometry, &source_texture);
    validate_staged_projection(&report, &project);

    let target = ImportTarget::editor();
    let store = ProjectImportStore::open(&project).expect("open published ProjectImportStore");
    let registry = store.registry();
    let model_key = acacia_asset::AssetKey::parse(MODEL_KEY).expect("parse MODEL_KEY");
    let texture_key = acacia_asset::AssetKey::parse(TEXTURE_KEY).expect("parse TEXTURE_KEY");
    let model_entry = registry
        .lookup_by_key(&model_key)
        .expect("reviewed model registry entry should exist");
    let texture_entry = registry
        .lookup_by_key(&texture_key)
        .expect("reviewed texture registry entry should exist");
    let manifest = store
        .manifest(&target)
        .expect("reviewed editor target manifest should exist");
    let model_record = manifest
        .get(&model_key)
        .expect("reviewed model manifest record should exist");
    let texture_record = manifest
        .get(&texture_key)
        .expect("reviewed texture manifest record should exist");

    validate_scene_projection(
        &store,
        &target,
        &report,
        model_entry,
        texture_entry,
        model_record,
        texture_record,
    );
    validate_registry_projection(
        &project,
        &report,
        model_entry,
        texture_entry,
        model_record,
        texture_record,
    );
    validate_object_digests(&store, model_record, texture_record);
}

#[test]
#[ignore = "Requires the staged acacia-import-worker fixture via ACACIA_IMPORT_FIXTURE_WORKER_PATH"]
fn rejected_model_inputs_publish_no_import_state() {
    support::stage_import_worker_beside(Path::new(acacia_bin()));
    let fixtures = support::fixture_root("import_workflows");

    for case in RejectedCase::ALL {
        let tempdir = tempfile::tempdir().expect("create rejected-import tempdir");
        let project = tempdir.path().join("project");
        write_import_project(&project);

        let external = tempdir.path().join(case.file_name());
        fs::copy(fixtures.join(case.file_name()), &external)
            .unwrap_or_else(|error| panic!("copy {}: {error}", case.file_name()));

        let before = PublicationProjection::capture(&project);
        let output = run_acacia_import_source(&project, &external, "editor", true);
        assert!(
            !output.status.success(),
            "rejected case `{}` unexpectedly succeeded via CLI model import",
            case.id()
        );
        assert!(
            output.stdout.is_empty(),
            "rejected CLI model import `{}` must not emit JSON stdout: {}",
            case.id(),
            String::from_utf8_lossy(&output.stdout)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.trim().is_empty(),
            "rejected CLI model import `{}` produced empty stderr",
            case.id()
        );
        for snippet in case.expected_error_snippets() {
            assert!(
                stderr.contains(snippet),
                "rejected case `{}` stderr missing `{snippet}`:\n{stderr}",
                case.id()
            );
        }

        assert_eq!(
            PublicationProjection::capture(&project),
            before,
            "rejected case `{}` mutated import publication state",
            case.id()
        );
        assert_eq!(
            PublicationCounts::capture(&project),
            PublicationCounts::default(),
            "rejected case `{}` left non-zero publication counts",
            case.id()
        );

        // Project-wide `acacia import` also runs the real worker over the glTF
        // cases, which discovery hands to the importer, and must reject them.
        if !matches!(case, RejectedCase::UnsupportedExtension) {
            let worker_project_dir = tempfile::tempdir().expect("create worker-rejection tempdir");
            let worker_project = worker_project_dir.path().join("project");
            write_import_project(&worker_project);
            fs::copy(
                fixtures.join(case.file_name()),
                worker_project.join("assets").join(case.file_name()),
            )
            .expect("stage rejected glTF under assets/");

            let before_worker = PublicationProjection::capture(&worker_project);
            let worker_output = run_acacia_import_project(&worker_project, "editor");
            assert!(
                !worker_output.status.success(),
                "worker project import for `{}` unexpectedly succeeded",
                case.id()
            );
            let worker_stderr = String::from_utf8_lossy(&worker_output.stderr);
            assert!(
                worker_stderr.contains("import analysis failed for") && worker_stderr.contains(case.file_name()),
                "worker project import `{}` stderr did not identify analysis failure and source path:\n{worker_stderr}",
                case.id()
            );
            assert_eq!(
                PublicationProjection::capture(&worker_project),
                before_worker,
                "worker project import `{}` mutated publication state",
                case.id()
            );
            assert_eq!(
                PublicationCounts::capture(&worker_project),
                PublicationCounts::default(),
                "worker project import `{}` left non-zero publication counts",
                case.id()
            );
        }
    }
}

#[test]
#[ignore = "Requires the staged acacia-import-worker fixture via ACACIA_IMPORT_FIXTURE_WORKER_PATH"]
fn an_import_prints_the_report_its_job_record_keeps() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    let arguments = ["import", "--json"];
    let (stdout, stderr) = finished(run_cli(project, &arguments), 1, &arguments);
    assert_eq!(stdout, "");
    let job = recorded_job(project).unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(
        stderr,
        format!("error: {}\n", job.result.unwrap()["error"]["message"].as_str().unwrap())
    );

    support::stage_import_worker_beside(Path::new(acacia_bin()));
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    fs::create_dir(project.join("assets")).unwrap();
    let (stdout, _) = finished(run_cli(project, &arguments), 0, &arguments);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["executedCount"], 0);
    let job = recorded_job(project).unwrap();
    assert_eq!(job.status, JobStatus::Succeeded);
    assert_eq!(job.result.unwrap()["value"], report);
}

fn write_import_project(project: &Path) {
    fs::create_dir_all(project.join("assets")).expect("create project assets directory");
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"reviewed-import\"\nversion = \"0.1.0\"\n\n\
         [engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = [\"acacia-rendering\", \"acacia-import-gltf\"]\n",
    )
    .expect("write acacia.toml");
}

fn run_acacia_import_source(project: &Path, source: &Path, role: &str, json: bool) -> Output {
    let mut command = Command::new(acacia_bin());
    command
        .arg("import")
        .arg(source)
        .arg("--project")
        .arg(project)
        .args(["--role", role]);
    if json {
        command.arg("--json");
    }
    command.output().expect("execute acacia import <source>")
}

fn run_acacia_import_project(project: &Path, role: &str) -> Output {
    Command::new(acacia_bin())
        .arg("import")
        .arg("--project")
        .arg(project)
        .args(["--role", role])
        .output()
        .expect("execute acacia import --project")
}

fn validate_source_projection(
    report: &ImportModelReport,
    source_gltf: &Path,
    source_geometry: &Path,
    source_texture: &Path,
) {
    let canonical_source = source_gltf.canonicalize().expect("canonicalize source glTF");
    assert_eq!(report.source_path, canonical_source);

    let expected = BTreeMap::from([
        (
            "reviewed-geometry.bin".to_owned(),
            (
                "reviewed-geometry.bin".to_owned(),
                hash_file(source_geometry).expect("hash geometry").to_string(),
                StagedDependencyKind::Auxiliary,
            ),
        ),
        (
            "textures/reviewed-red.png".to_owned(),
            (
                "textures/reviewed-red.png".to_owned(),
                hash_file(source_texture).expect("hash texture").to_string(),
                StagedDependencyKind::Texture,
            ),
        ),
    ]);
    let actual: BTreeMap<_, _> = report
        .staged_dependencies
        .iter()
        .map(|dependency| {
            (
                dependency.reference.clone(),
                (
                    path_text(&dependency.source_relative_path),
                    hash_file(&dependency.source_path)
                        .expect("hash reported dependency source")
                        .to_string(),
                    dependency.kind,
                ),
            )
        })
        .collect();
    assert_eq!(actual, expected, "source dependency projection differed");
}

fn validate_staged_projection(report: &ImportModelReport, project: &Path) {
    let expected_primary = project.join("assets/imported/reviewed-textured/reviewed-textured.gltf");
    assert_eq!(report.staged_path, expected_primary);

    let source_digest = hash_file(&report.source_path).expect("hash primary source");
    let staged_digest = hash_file(&report.staged_path).expect("hash staged primary");
    assert_eq!(staged_digest, source_digest, "staged primary digest differed");

    let expected = BTreeMap::from([
        (
            "reviewed-geometry.bin".to_owned(),
            "assets/imported/reviewed-textured/reviewed-geometry.bin".to_owned(),
        ),
        (
            "textures/reviewed-red.png".to_owned(),
            "assets/imported/reviewed-textured/textures/reviewed-red.png".to_owned(),
        ),
    ]);
    let actual: BTreeMap<_, _> = report
        .staged_dependencies
        .iter()
        .map(|dependency| {
            let source = hash_file(&dependency.source_path).expect("hash source dep");
            let staged = hash_file(&dependency.staged_path).expect("hash staged dep");
            assert_eq!(staged, source, "staged dep `{}` digest differed", dependency.reference);
            let relative = dependency
                .staged_path
                .strip_prefix(project)
                .expect("staged dependency must reside inside project");
            (dependency.reference.clone(), path_text(relative))
        })
        .collect();
    assert_eq!(actual, expected, "staged dependency projection differed");
}

fn validate_scene_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    report: &ImportModelReport,
    model_entry: &acacia_asset::RegistryEntry,
    texture_entry: &acacia_asset::RegistryEntry,
    model_record: &acacia_asset::ImportRecord,
    texture_record: &acacia_asset::ImportRecord,
) {
    assert_eq!(report.imported_texture_ids.len(), 1);
    let texture_id = report.imported_texture_ids[0];
    assert_eq!(model_entry.id(), report.asset_id);
    assert_eq!(model_entry.type_name(), "acacia.mesh.mesh");
    assert_eq!(texture_entry.id(), texture_id);
    assert_eq!(texture_entry.type_name(), "acacia.image.texture");

    let texture_setting = model_entry
        .importer()
        .and_then(|importer| importer.settings().get("textures"))
        .and_then(acacia_binary::Value::as_table)
        .and_then(|textures| textures.get("textures/reviewed-red.png"))
        .and_then(acacia_binary::Value::as_str);
    assert_eq!(texture_setting, Some(TEXTURE_KEY));

    let mut actual_outputs: Vec<_> = model_record
        .outputs
        .iter()
        .map(|output| (output.subasset.clone(), output.type_name.clone()))
        .collect();
    actual_outputs.sort();
    assert_eq!(
        actual_outputs,
        [
            (None, "acacia.mesh.mesh".to_owned()),
            (
                Some("material/0.acaciadata".to_owned()),
                "acacia.material.pbrmaterial".to_owned(),
            ),
            (Some("node.acacia".to_owned()), "acacia.node.nodeasset".to_owned()),
        ]
    );

    let texture_outputs: Vec<_> = texture_record
        .outputs
        .iter()
        .map(|output| (output.subasset.as_deref(), output.type_name.as_str()))
        .collect();
    assert_eq!(texture_outputs, [(None, "acacia.image.texture")]);

    let texture_bytes = store
        .read_output(target, texture_id)
        .expect("read texture output")
        .expect("texture output present");
    assert_eq!(texture_bytes.get(..4), Some(b"ATEX".as_slice()));

    validate_material_projection(store, target, model_record, texture_id);
    validate_hierarchy_projection(store, target, model_record);
    validate_mesh_projection(store, target, report.asset_id);
}

fn validate_mesh_projection(store: &ProjectImportStore, target: &ImportTarget, mesh_id: AssetId) {
    let bytes = store
        .read_output(target, mesh_id)
        .expect("read mesh output")
        .expect("mesh output present");
    let mesh = acacia_binary::typed_payload::decode::<DecodedMesh>("acacia.mesh.mesh", &bytes)
        .expect("decode typed acacia.mesh.mesh payload");
    assert_eq!(mesh.base.positions, [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    assert_eq!(mesh.base.indices, [0, 1, 2]);
    let uvs = match &mesh.base.attributes {
        DecodedMeshVertex::PositionNormalUV { uvs, .. } => uvs,
        _ => panic!("expected PositionNormalUV mesh vertex attributes"),
    };
    assert_eq!(uvs, &[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    assert_eq!(mesh.base.uv_sets.as_slice(), std::slice::from_ref(uvs));
    assert_eq!(mesh.base.bounds.min, glam::Vec3::new(0.0, 0.0, 0.0));
    assert_eq!(mesh.base.bounds.max, glam::Vec3::new(1.0, 1.0, 0.0));
    assert!(matches!(mesh.lods, DecodedMeshLod::None));
}

fn validate_material_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    record: &acacia_asset::ImportRecord,
    texture_id: AssetId,
) {
    let material = output(record, Some("material/0.acaciadata"));
    let bytes = store
        .read_output(target, material.asset_id)
        .expect("read material output")
        .expect("material output present");
    let decoded = acacia_binary::binary_value::decode(&bytes).expect("decode material binary value");
    let table = decoded.as_table().expect("material value is a table");

    let texture = texture_id.to_string();
    assert_eq!(
        table.get("type").and_then(acacia_binary::Value::as_str),
        Some("acacia.material.pbrmaterial")
    );
    assert_eq!(
        table.get("albedo_texture").and_then(acacia_binary::Value::as_str),
        Some(texture.as_str())
    );
    assert_eq!(
        table.get("metallic").and_then(acacia_binary::Value::as_float),
        Some(0.125)
    );
    assert_eq!(
        table.get("roughness").and_then(acacia_binary::Value::as_float),
        Some(0.625)
    );
    let base_color: Vec<f32> = table
        .get("base_color")
        .and_then(acacia_binary::Value::as_array)
        .expect("material base_color array")
        .iter()
        .map(|value| value.as_float().expect("base_color channel float") as f32)
        .collect();
    // The file's linear factor of 0.25, 0.5 and 0.75, encoded in sRGB.
    assert!(
        glam::Vec4::from_slice(&base_color).abs_diff_eq(glam::Vec4::new(0.537_098_7, 0.735_357, 0.880_825, 1.0), 1e-6),
        "{base_color:?}"
    );
}

fn validate_hierarchy_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    record: &acacia_asset::ImportRecord,
) {
    let node_output = output(record, Some("node.acacia"));
    let bytes = store
        .read_output(target, node_output.asset_id)
        .expect("read node output")
        .expect("node output present");
    let file = acacia_node::binary::read::read_binary(&bytes).expect("decode reviewed node binary");
    let names: BTreeMap<_, _> = file.nodes.iter().map(|node| (node.id, &*node.name)).collect();
    let actual: Vec<_> = file
        .nodes
        .iter()
        .map(|node| {
            (
                &*node.name,
                node.parent
                    .map(|parent| *names.get(&parent).expect("known parent node")),
                node.components.len(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            ("reviewed-textured", None, 0),
            ("ReviewedRoot", Some("reviewed-textured"), 0),
            ("ReviewedTriangle", Some("ReviewedRoot"), 2),
        ]
    );
}

fn validate_registry_projection(
    project: &Path,
    report: &ImportModelReport,
    model_entry: &acacia_asset::RegistryEntry,
    texture_entry: &acacia_asset::RegistryEntry,
    model_record: &acacia_asset::ImportRecord,
    texture_record: &acacia_asset::ImportRecord,
) {
    let texture_id = report.imported_texture_ids[0];
    assert_eq!(model_entry.id(), report.asset_id);
    assert_eq!(texture_entry.id(), texture_id);
    assert_eq!(model_record.action.primary().source_key().as_str(), MODEL_KEY);
    let staged_digest = hash_file(&report.staged_path).expect("hash staged model");
    assert_eq!(model_record.action.primary().content_sha256(), &staged_digest);

    let expected_inputs = BTreeMap::from([
        (
            "project://assets/imported/reviewed-textured/reviewed-geometry.bin".to_owned(),
            hash_file(&project.join("assets/imported/reviewed-textured/reviewed-geometry.bin"))
                .expect("hash staged geometry")
                .to_string(),
        ),
        (
            TEXTURE_KEY.to_owned(),
            hash_file(&project.join("assets/imported/reviewed-textured/textures/reviewed-red.png"))
                .expect("hash staged texture")
                .to_string(),
        ),
    ]);
    let actual_inputs: BTreeMap<_, _> = model_record
        .action
        .source_inputs()
        .iter()
        .map(|input| {
            assert!(!input.is_claimed(), "input {} should be unclaimed", input.source_key());
            let digest = input.content_sha256().expect("source input digest present").to_string();
            (input.source_key().to_string(), digest)
        })
        .collect();
    assert_eq!(actual_inputs, expected_inputs);

    let [dependency] = model_record.action.asset_dependencies() else {
        panic!(
            "expected one model asset dependency, got {}",
            model_record.action.asset_dependencies().len()
        );
    };
    assert_eq!(dependency.asset_id(), texture_id);
    assert_eq!(dependency.references(), [TEXTURE_KEY]);
    assert_eq!(
        dependency.object_sha256(),
        Some(&texture_record.outputs[0].object_sha256)
    );

    let mesh = output(model_record, None);
    let material = output(model_record, Some("material/0.acaciadata"));
    let node = output(model_record, Some("node.acacia"));
    assert_eq!(mesh.dependencies, [texture_id]);
    assert_eq!(material.dependencies, [texture_id]);

    let actual_node_deps: BTreeSet<_> = node.dependencies.iter().map(ToString::to_string).collect();
    let expected_node_deps = BTreeSet::from([mesh.asset_id.to_string(), material.asset_id.to_string()]);
    assert_eq!(actual_node_deps, expected_node_deps);
}

fn validate_object_digests(
    store: &ProjectImportStore,
    model_record: &acacia_asset::ImportRecord,
    texture_record: &acacia_asset::ImportRecord,
) {
    for output in model_record.outputs.iter().chain(texture_record.outputs.iter()) {
        let actual = hash_file(&store.object_path(&output.object_sha256)).expect("hash published object");
        assert_eq!(actual, output.object_sha256);
    }
}

fn output<'a>(record: &'a acacia_asset::ImportRecord, subasset: Option<&str>) -> &'a acacia_asset::ManifestOutput {
    record
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == subasset)
        .unwrap_or_else(|| panic!("missing manifest output for subasset {subasset:?}"))
}

impl PublicationProjection {
    fn capture(project: &Path) -> Self {
        let store = ProjectImportStore::open(project).expect("open ProjectImportStore");
        let manifest = store
            .manifest(&ImportTarget::editor())
            .map(|manifest| manifest.to_toml())
            .transpose()
            .expect("serialize manifest");
        let mut filesystem = Vec::new();
        for relative in [
            Path::new("imports/HEAD"),
            Path::new("caches/imports/objects"),
            Path::new("caches/imports/staging"),
            Path::new("assets/imported"),
        ] {
            project_tree(project, relative, &mut filesystem);
        }
        Self {
            generation: store.generation_sha256().map(ToString::to_string),
            registry: store.registry().to_toml().expect("serialize registry"),
            manifest,
            filesystem,
        }
    }
}

impl PublicationCounts {
    fn capture(project: &Path) -> Self {
        let store = ProjectImportStore::open(project).expect("open ProjectImportStore");
        let manifest = store.manifest(&ImportTarget::editor());
        let dependencies = manifest
            .into_iter()
            .flat_map(|manifest| manifest.all_records())
            .map(|record| (record.action.source_inputs().len() + record.action.asset_dependencies().len()) as u64)
            .sum();
        Self {
            registry: store.registry().all_entries().len() as u64,
            manifest: manifest.map_or(0, |manifest| manifest.len() as u64),
            objects: regular_file_count(&project.join("caches/imports/objects")),
            imported_sources: regular_file_count(&project.join("assets/imported")),
            dependencies,
            staging: regular_file_count(&project.join("caches/imports/staging")),
        }
    }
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
        Err(error) => panic!("inspect {}: {error}", path.display()),
    };
    if metadata.is_file() {
        output.push(FilesystemEntry {
            relative_path: path_text(relative),
            kind: "file",
            digest_or_target: Some(hash_file(&path).expect("hash tree file").to_string()),
        });
        return;
    }
    output.push(FilesystemEntry {
        relative_path: path_text(relative),
        kind: "dir",
        digest_or_target: None,
    });
    let mut children: Vec<_> = fs::read_dir(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .map(|entry| entry.expect("dir entry").file_name())
        .collect();
    children.sort();
    for child in children {
        project_tree(project, &relative.join(child), output);
    }
}

fn regular_file_count(root: &Path) -> u64 {
    if !root.exists() {
        return 0;
    }
    let mut count = 0;
    for entry in fs::read_dir(root).unwrap_or_else(|error| panic!("read {}: {error}", root.display())) {
        let entry = entry.expect("dir entry");
        let file_type = entry.file_type().expect("file type");
        if file_type.is_dir() {
            count += regular_file_count(&entry.path());
        } else if file_type.is_file() {
            count += 1;
        }
    }
    count
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
