use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{CompiledOutputState, ImportRole, ImportTarget, ProjectImportStore, RuntimeRole};
use acacia_core::{AssetId, ShaderBackend};
use acacia_shader::{ShaderLibrary, VariantKey};

use super::ProjectImportService;
use crate::test_support::fixture_worker_path;
use crate::{
    ArtifactChangeKind, EditorTargetHeal, ImportBatchCancellation, ImportBatchCompletion, ImportOptions,
    collect_project_material_inputs, root_compiled_asset_diagnostics,
};

fn common_wgsl(scale: &str) -> String {
    format!("fn tint_scale(color: vec4<f32>) -> vec4<f32> {{ return color * {scale}; }}\n")
}

fn surface_wgsl() -> &'static str {
    r#"#import "@acacia/render/surface.wgsl"
#import "common.wgsl"

struct MaterialParams {
    tint: vec4<f32>,
};

@group(3) @binding(0)
var<uniform> material: MaterialParams;

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {
    return acacia_surface_vertex(input, instance_index);
}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {
    return tint_scale(input.color * material.tint);
}
"#
}

fn material_shader_acaciadata(shader_ref: &str) -> String {
    format!(
        r#"type = "acacia.material.materialshader"
schema = 0
shader = "{shader_ref}"
samplers = []

[[properties]]
kind = "color"
name = "tint"
default = {{ color = {{ r = 1.0, g = 1.0, b = 1.0, a = 1.0 }} }}

[[passes]]
name = "surface"
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#
    )
}

fn material_instance_acaciadata(shader_ref: &str) -> String {
    format!(
        r#"type = "acacia.material.materialinstance"
schema = 0
shader = "{shader_ref}"

[properties]
tint = {{ color = {{ r = 0.25, g = 0.5, b = 0.75, a = 1.0 }} }}
"#
    )
}

fn write_manifest(project_root: &Path, packages: &[&str]) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        project_root.join("stage2-materials.acaprj"),
        format!(
            "[project]\n\n[engine]\nversion = \"acacia-test-engine\"\n\n\
             [engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .expect("write <name>.acaprj");
}

struct MaterialProjectFixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

impl MaterialProjectFixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("create project tempdir");
        let root = temp.path().canonicalize().expect("canonical project root");
        fs::create_dir_all(root.join("assets/shaders")).expect("create shaders dir");
        fs::create_dir_all(root.join("assets/materials")).expect("create materials dir");
        write_manifest(&root, &["acacia-rendering"]);
        fs::write(root.join("assets/shaders/common.wgsl"), common_wgsl("1.0")).expect("write common.wgsl");
        fs::write(root.join("assets/shaders/surface.wgsl"), surface_wgsl()).expect("write surface.wgsl");
        fs::write(
            root.join("assets/materials/surface.acaciadata"),
            material_shader_acaciadata("project://assets/shaders/surface.wgsl"),
        )
        .expect("write surface.acaciadata");
        fs::write(
            root.join("assets/materials/surface_inst.acaciadata"),
            material_instance_acaciadata("project://assets/materials/surface.acaciadata"),
        )
        .expect("write surface_inst.acaciadata");
        fs::write(root.join("assets/unrelated.txt"), b"initial note").expect("write unrelated.txt");
        Self { _temp: temp, root }
    }

    fn open_service(&self, target: &ImportTarget) -> ProjectImportService {
        ProjectImportService::open_with_worker(&self.root, target.role().runtime_role(), target, &fixture_worker_path())
            .expect("open fixture import service")
    }

    fn asset_id(&self, registry_path: &str) -> AssetId {
        ProjectImportStore::open(&self.root)
            .expect("open import store")
            .registry()
            .lookup_by_path(registry_path)
            .unwrap_or_else(|| panic!("asset {registry_path} must be registered"))
            .id()
    }
}

fn editor_target() -> ImportTarget {
    ImportTarget::for_role("linux", ImportRole::Editor).expect("valid linux editor target")
}

#[test]
fn stage2_publishes_compiled_shaders_materials_shader_library_and_skips_unrelated_edits() {
    let project = MaterialProjectFixture::new();
    let target = editor_target();
    let service = project.open_service(&target);

    let (_, first_report) = service.import_all_report().expect("first editor import");
    assert!(first_report.project_materials.compiled);
    assert_eq!(first_report.project_materials.shader_backend_compiles, 2);
    assert_eq!(first_report.project_materials.material_shader_compiles, 1);
    assert_eq!(first_report.project_materials.material_instance_compiles, 1);
    assert!(first_report.compiled_diagnostics.is_empty());

    let store = ProjectImportStore::open(&project.root).expect("open committed store");
    let common_id = project.asset_id("assets/shaders/common.wgsl");
    let surface_id = project.asset_id("assets/shaders/surface.wgsl");
    let ms_id = project.asset_id("assets/materials/surface.acaciadata");
    let mi_id = project.asset_id("assets/materials/surface_inst.acaciadata");
    let manifest = store.manifest(&target).expect("editor manifest");

    assert!(manifest.is_build_only(common_id));
    assert!(store.read_output(&target, common_id).unwrap().is_none());
    assert!(store.read_raw_output(&target, common_id).unwrap().is_some());

    let shader_bytes = store
        .read_output(&target, surface_id)
        .unwrap()
        .expect("compiled shader asset");
    let decoded_shader = acacia_shader::engine::decode_shader(&shader_bytes).expect("decode compiled Shader");
    assert_eq!(
        acacia_shader::engine::shader_key(&decoded_shader).shader,
        format!("project://{surface_id}")
    );
    let raw_wgsl = store
        .read_raw_output(&target, surface_id)
        .unwrap()
        .expect("raw Stage 1 WGSL");
    assert!(String::from_utf8(raw_wgsl).unwrap().contains("fn vs_main"));

    let library_bytes = store
        .read_shader_library(&target)
        .unwrap()
        .expect("compiled shaders.acsl");
    let library = ShaderLibrary::decode(&library_bytes).expect("decode ShaderLibrary");
    assert_eq!(library.len(), 1);
    let key = VariantKey::new(format!("project://{surface_id}"), Default::default());
    assert!(library.package(&key).is_ok());

    let ms_bytes = store
        .read_output(&target, ms_id)
        .unwrap()
        .expect("compiled MaterialShader");
    let ms_val = acacia_binary::binary_value::decode(&ms_bytes).expect("decode compiled MaterialShader");
    let ms_digest = ms_val
        .get("descriptor_digest")
        .expect("compiled MaterialShader carries descriptor_digest");
    let mi_bytes = store
        .read_output(&target, mi_id)
        .unwrap()
        .expect("compiled MaterialInstance");
    let mi_val = acacia_binary::binary_value::decode(&mi_bytes).expect("decode compiled MaterialInstance");
    assert_eq!(
        mi_val.get("shader_descriptor_digest"),
        Some(ms_digest),
        "compiled MaterialInstance digest must match compiled MaterialShader"
    );

    // Verify shared input collection and stamp check report up-to-date.
    let backends = [ShaderBackend::Ash, ShaderBackend::Wgpu];
    let collected = collect_project_material_inputs(&store, &target, &backends, false, false)
        .expect("collect project material inputs");
    assert!(collected.manifest_up_to_date);
    assert_eq!(collected.shaders.len(), 2);
    assert_eq!(collected.material_shaders.len(), 1);
    assert_eq!(collected.material_instances.len(), 1);
    assert_eq!(
        manifest.shader_library().unwrap().compilation_stamp,
        collected.compilation_stamp
    );
    assert!(acacia_paths::project_shaders_dir(&project.root).is_dir());

    // Unrelated edit skips Stage 2 completely (O(1) stamp hit) and preserves compiled outputs.
    fs::write(project.root.join("assets/unrelated.txt"), b"edited note").expect("edit unrelated.txt");
    let (_, unrelated_report) = service.import_all_report().expect("unrelated import");
    assert!(!unrelated_report.project_materials.compiled);
    assert_eq!(unrelated_report.project_materials.shader_backend_compiles, 0);
    assert_eq!(unrelated_report.project_materials.material_shader_compiles, 0);
    assert_eq!(unrelated_report.project_materials.material_instance_compiles, 0);
    assert!(unrelated_report.compiled_diagnostics.is_empty());

    let after_store = ProjectImportStore::open(&project.root).expect("reopen store");
    let after_manifest = after_store.manifest(&target).expect("manifest after unrelated edit");
    assert_eq!(after_manifest.shader_library(), manifest.shader_library());
    assert_eq!(
        after_manifest.compiled_outputs().cloned().collect::<Vec<_>>(),
        manifest.compiled_outputs().cloned().collect::<Vec<_>>()
    );
}

#[test]
fn stage2_editing_imported_wgsl_updates_downstream_materials_and_reports_them_changed() {
    let project = MaterialProjectFixture::new();
    let target = editor_target();
    let service = project.open_service(&target);
    service.import_all().expect("initial import");

    let common_id = project.asset_id("assets/shaders/common.wgsl");
    let surface_id = project.asset_id("assets/shaders/surface.wgsl");
    let ms_id = project.asset_id("assets/materials/surface.acaciadata");
    let mi_id = project.asset_id("assets/materials/surface_inst.acaciadata");

    let before_store = ProjectImportStore::open(&project.root).expect("open before store");
    let before_mi = before_store.read_output(&target, mi_id).unwrap().unwrap();

    // Edit only common.wgsl and run a selected batch covering only common.wgsl.
    let common_path = project.root.join("assets/shaders/common.wgsl");
    fs::write(&common_path, common_wgsl("0.5")).expect("edit common.wgsl");
    let completion = service
        .import_files_with_progress(
            std::slice::from_ref(&common_path),
            ImportOptions::default(),
            &ImportBatchCancellation::new(),
            |_| {},
        )
        .expect("selected batch after editing common.wgsl");

    let ImportBatchCompletion::Published {
        outcomes,
        compiled_diagnostics,
        ..
    } = completion
    else {
        panic!("expected published completion");
    };
    assert!(compiled_diagnostics.is_empty());

    let changed_ids: HashSet<AssetId> = outcomes
        .iter()
        .flat_map(|outcome| outcome.artifacts.iter())
        .filter(|artifact| matches!(artifact.kind, ArtifactChangeKind::Added | ArtifactChangeKind::Updated))
        .map(|artifact| artifact.asset_id)
        .collect();
    assert!(!changed_ids.contains(&common_id), "BuildOnly include must not publish");
    assert!(
        changed_ids.contains(&surface_id),
        "importing shader must report changed"
    );
    assert!(
        changed_ids.contains(&ms_id),
        "downstream MaterialShader must report changed"
    );
    assert!(
        changed_ids.contains(&mi_id),
        "downstream MaterialInstance must report changed"
    );

    let after_store = ProjectImportStore::open(&project.root).expect("open after store");
    let after_mi = after_store.read_output(&target, mi_id).unwrap().unwrap();
    assert_ne!(after_mi, before_mi, "compiled MaterialInstance bytes must update");
}

#[test]
fn stage2_broken_wgsl_in_editor_isolates_failure_reports_root_once_keeps_last_good_and_clears_on_fix() {
    let project = MaterialProjectFixture::new();
    let target = editor_target();
    let service = project.open_service(&target);
    service.import_all().expect("initial valid import");

    let common_id = project.asset_id("assets/shaders/common.wgsl");
    let surface_id = project.asset_id("assets/shaders/surface.wgsl");
    let ms_id = project.asset_id("assets/materials/surface.acaciadata");
    let mi_id = project.asset_id("assets/materials/surface_inst.acaciadata");
    let note_id = project.asset_id("assets/unrelated.txt");

    let good_store = ProjectImportStore::open(&project.root).expect("open good store");
    let good_mi_bytes = good_store.read_output(&target, mi_id).unwrap().unwrap();

    // Break common.wgsl AND edit unrelated.txt at the same time.
    fs::write(
        project.root.join("assets/shaders/common.wgsl"),
        "fn tint_scale(color: vec4<f32>) -> vec4<f32> { return broken_symbol; }\n",
    )
    .expect("break common.wgsl");
    fs::write(project.root.join("assets/unrelated.txt"), b"updated while broken").expect("edit unrelated.txt");

    let completion = service
        .import_all_with_progress(&ImportBatchCancellation::new(), |_| {})
        .expect("editor role isolates WGSL compile failures");
    let ImportBatchCompletion::Published {
        compiled_diagnostics, ..
    } = completion
    else {
        panic!("expected published completion");
    };
    // Only the root failure (common.wgsl) is emitted in compiled_diagnostics.
    assert_eq!(compiled_diagnostics.len(), 1, "{compiled_diagnostics:?}");
    assert_eq!(compiled_diagnostics[0].asset_id, common_id);
    assert_eq!(compiled_diagnostics[0].source_path, "assets/shaders/common.wgsl");

    let broken_store = ProjectImportStore::open(&project.root).expect("open broken store");
    assert_eq!(
        broken_store.read_output(&target, note_id).unwrap().unwrap(),
        b"updated while broken",
        "unrelated asset must still commit"
    );
    let broken_manifest = broken_store.manifest(&target).expect("broken manifest");
    // Every dependent is recorded as Failed in the manifest, while compatible last_good remains published.
    for id in [common_id, surface_id, ms_id, mi_id] {
        assert!(
            matches!(
                broken_manifest.compiled_output(id).map(|c| &c.state),
                Some(CompiledOutputState::Failed { .. })
            ),
            "asset {id} must be recorded Failed"
        );
    }
    assert_eq!(
        broken_store.read_output(&target, mi_id).unwrap().unwrap(),
        good_mi_bytes,
        "compatible last_good must stay published during typo regression"
    );

    // Editing another unrelated file while common.wgsl stays broken skips Stage 2 and emits no duplicate diagnostic.
    fs::write(project.root.join("assets/unrelated.txt"), b"second unrelated edit").expect("edit unrelated again");
    let (_, repeat_report) = service.import_all_report().expect("unrelated import while broken");
    assert!(!repeat_report.project_materials.compiled);
    assert!(repeat_report.compiled_diagnostics.is_empty());

    // Fixing common.wgsl recovers every asset and clears all root diagnostics.
    fs::write(project.root.join("assets/shaders/common.wgsl"), common_wgsl("0.75")).expect("fix common.wgsl");
    let (_, fixed_report) = service.import_all_report().expect("fixed import");
    assert!(fixed_report.project_materials.compiled);
    assert!(fixed_report.compiled_diagnostics.is_empty());

    let fixed_store = ProjectImportStore::open(&project.root).expect("open fixed store");
    let fixed_manifest = fixed_store.manifest(&target).expect("fixed manifest");
    assert!(root_compiled_asset_diagnostics(fixed_manifest).is_empty());
    assert!(matches!(
        fixed_manifest.compiled_output(surface_id).map(|c| &c.state),
        Some(CompiledOutputState::Ready { .. })
    ));
    assert!(matches!(
        fixed_manifest.compiled_output(ms_id).map(|c| &c.state),
        Some(CompiledOutputState::Ready { .. })
    ));
    assert!(matches!(
        fixed_manifest.compiled_output(mi_id).map(|c| &c.state),
        Some(CompiledOutputState::Ready { .. })
    ));
}

#[test]
fn stage2_has_pending_changes_tracks_compilation_stamp_changes() {
    let project = MaterialProjectFixture::new();
    let target = editor_target();
    let service = project.open_service(&target);

    assert!(matches!(
        service.prepare_editor_target().expect("first prepare"),
        EditorTargetHeal::FirstImport { .. }
    ));
    assert_eq!(
        service.prepare_editor_target().expect("clean reopen prepare"),
        EditorTargetHeal::AlreadyImported
    );

    // Changing <name>.acaprj (enabling acacia-compute) changes the Stage 2 stamp -> pending changes become true.
    write_manifest(&project.root, &["acacia-rendering", "acacia-compute"]);
    let before_stamp = ProjectImportStore::open(&project.root)
        .unwrap()
        .manifest(&target)
        .unwrap()
        .shader_library()
        .unwrap()
        .compilation_stamp
        .clone();
    assert!(matches!(
        service
            .prepare_editor_target()
            .expect("prepare after <name>.acaprj change"),
        EditorTargetHeal::RefreshedStale { .. }
    ));
    let after_stamp = ProjectImportStore::open(&project.root)
        .unwrap()
        .manifest(&target)
        .unwrap()
        .shader_library()
        .unwrap()
        .compilation_stamp
        .clone();
    assert_ne!(after_stamp, before_stamp);
    assert_eq!(
        service.prepare_editor_target().expect("clean after stamp refresh"),
        EditorTargetHeal::AlreadyImported
    );
}

#[test]
fn stage2_check_reads_a_compiled_object_only_when_its_metadata_changed() {
    let project = MaterialProjectFixture::new();
    let target = editor_target();
    let service = project.open_service(&target);
    service.prepare_editor_target().expect("first prepare");
    let hashes = std::sync::Arc::clone(
        service
            .lock_pipeline()
            .expect("lock pipeline")
            .as_ref()
            .expect("open pipeline")
            .source_hashes(),
    );
    let hour = std::time::Duration::from_secs(3600);
    *hashes.now.lock().unwrap() = Some(std::time::SystemTime::now() + hour);
    let prepare = || service.prepare_editor_target().expect("prepare");
    assert_eq!(prepare(), EditorTargetHeal::AlreadyImported);

    let store = ProjectImportStore::open(&project.root).expect("open store");
    let library = store.manifest(&target).unwrap().shader_library().unwrap();
    let object = store.object_path(&library.object_sha256);
    let content = fs::read(&object).expect("read library");
    let mut corrupted = content.clone();
    corrupted[0] ^= 1;
    fs::write(&object, &corrupted).expect("corrupt library");
    hashes.vouch_for(&project.root, &object);
    assert_eq!(prepare(), EditorTargetHeal::AlreadyImported);

    let file = fs::File::options().write(true).open(&object).expect("open library");
    file.set_modified(std::time::SystemTime::now() - hour)
        .expect("age library");
    assert!(matches!(prepare(), EditorTargetHeal::RefreshedStale { .. }));
    assert_eq!(fs::read(&object).expect("read library"), content);
}

#[test]
fn stage2_server_role_marks_all_shaders_and_materials_build_only() {
    let project = MaterialProjectFixture::new();
    let server_target = ImportTarget::for_role("linux", ImportRole::Server).expect("server target");
    let service = project.open_service(&server_target);

    let (_, report) = service.import_all_report().expect("server import");
    assert!(report.project_materials.compiled);
    assert_eq!(report.project_materials.shader_backend_compiles, 0);
    assert_eq!(report.project_materials.material_shader_compiles, 0);
    assert_eq!(report.project_materials.material_instance_compiles, 0);

    let store = ProjectImportStore::open(&project.root).expect("open server store");
    let manifest = store.manifest(&server_target).expect("server manifest");
    for path in [
        "assets/shaders/common.wgsl",
        "assets/shaders/surface.wgsl",
        "assets/materials/surface.acaciadata",
        "assets/materials/surface_inst.acaciadata",
    ] {
        let id = project.asset_id(path);
        assert!(manifest.is_build_only(id), "{path} must be BuildOnly on server");
        assert!(store.read_output(&server_target, id).unwrap().is_none());
    }
    let library = ShaderLibrary::decode(&store.read_shader_library(&server_target).unwrap().unwrap())
        .expect("decode empty server library");
    assert!(library.is_empty());
    assert!(manifest.shader_library().unwrap().backends.is_empty());
}

#[test]
fn stage2_client_target_excludes_editor_only_shaders() {
    let project = MaterialProjectFixture::new();
    fs::create_dir_all(project.root.join("assets/editor")).expect("create editor dir");
    fs::write(
        project.root.join("assets/editor/broken_preview.wgsl"),
        "fn broken() -> vec4<f32> { return nonexistent_editor_symbol; }\n",
    )
    .expect("write broken editor-only shader");

    let client_target = ImportTarget::for_role("linux", ImportRole::Client).expect("linux client target");
    let service = project.open_service(&client_target);
    service
        .import_all()
        .expect("client import must exclude broken editor-only shaders");

    let store = ProjectImportStore::open(&project.root).expect("open client store");
    let manifest = store.manifest(&client_target).expect("client manifest");
    if let Some(editor_entry) = store.registry().lookup_by_path("assets/editor/broken_preview.wgsl") {
        assert!(
            manifest.compiled_output(editor_entry.id()).is_none(),
            "editor-only shader must not appear in client compiled_outputs"
        );
    }
    let surface_id = project.asset_id("assets/shaders/surface.wgsl");
    assert!(matches!(
        manifest.compiled_output(surface_id).map(|c| &c.state),
        Some(CompiledOutputState::Ready { .. })
    ));
    let library = ShaderLibrary::decode(&store.read_shader_library(&client_target).unwrap().unwrap())
        .expect("decode client shader library");
    assert_eq!(library.len(), 1);
}

#[test]
#[cfg(not(target_os = "macos"))]
fn stage2_non_macos_macos_target_allows_include_only_and_rejects_runnable() {
    let temp = tempfile::tempdir().expect("create project tempdir");
    let root = temp.path().canonicalize().expect("canonical project root");
    fs::create_dir_all(root.join("assets/shaders")).expect("create shaders dir");
    write_manifest(&root, &["acacia-rendering"]);
    fs::write(root.join("assets/shaders/common.wgsl"), common_wgsl("1.0")).expect("write include-only shader");

    let macos_client = ImportTarget::for_role("macos", ImportRole::Client).expect("macos client target");
    let service =
        ProjectImportService::open_with_worker(&root, RuntimeRole::Client, &macos_client, &fixture_worker_path())
            .expect("open macos client service");
    service
        .import_all()
        .expect("project with only include-only WGSL must import for macOS off macOS");

    fs::write(root.join("assets/shaders/surface.wgsl"), surface_wgsl()).expect("write runnable shader");
    let error = service
        .import_all()
        .expect_err("project with runnable WGSL must fail for macOS target off macOS")
        .to_string();
    assert!(error.contains("Metal"), "{error}");
    assert!(error.contains("xcrun"), "{error}");
}

#[test]
fn collect_project_material_inputs_decodes_exact_raw_sha256_bytes() {
    let project = MaterialProjectFixture::new();
    let target = editor_target();
    let service = project.open_service(&target);
    service.import_all().expect("import project materials");

    let store = ProjectImportStore::open(&project.root).expect("open store");
    let backends = [ShaderBackend::Ash, ShaderBackend::Wgpu];
    let collected = collect_project_material_inputs(&store, &target, &backends, false, false)
        .expect("collect project material inputs");

    assert!(!collected.shaders.is_empty());
    for shader in &collected.shaders {
        assert_eq!(
            acacia_asset::Sha256Digest::from_bytes(shader.source_sha256),
            acacia_asset::hash_bytes(shader.source.as_bytes()),
            "decoded source_sha256 bytes must match raw SHA-256 of {}",
            shader.virtual_path
        );
    }
    for material in collected
        .material_shaders
        .iter()
        .chain(collected.material_instances.iter())
    {
        assert_eq!(
            acacia_asset::Sha256Digest::from_bytes(material.raw_sha256),
            acacia_asset::hash_bytes(&material.raw_bytes),
            "decoded raw_sha256 bytes must match raw SHA-256 of {}",
            material.virtual_path
        );
    }
}
