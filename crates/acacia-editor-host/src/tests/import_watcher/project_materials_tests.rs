use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{ConsoleLevel, console_entries_with_diagnostics};

use super::ImportWatcher;
use super::build_import_watcher;

fn write_material_project(project_dir: &Path, common_wgsl: &str) {
    fs::create_dir_all(project_dir.join("assets/shaders")).expect("create shaders dir");
    fs::create_dir_all(project_dir.join("assets/materials")).expect("create materials dir");
    fs::write(
        project_dir.join("watcher-materials.acaprj"),
        "[project]\n\n[engine]\nversion = \"acacia-test-engine\"\n\n\
         [engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .expect("write <name>.acaprj");
    fs::write(project_dir.join("assets/shaders/common.wgsl"), common_wgsl).expect("write common.wgsl");
    fs::write(
        project_dir.join("assets/shaders/surface.wgsl"),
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
"#,
    )
    .expect("write surface.wgsl");
    fs::write(
        project_dir.join("assets/materials/surface.acaciadata"),
        r#"type = "acacia.material.materialshader"
schema = 0
shader = "project://assets/shaders/surface.wgsl"
samplers = []

[[properties]]
kind = "color"
name = "tint"
default = { color = { r = 1.0, g = 1.0, b = 1.0, a = 1.0 } }

[[passes]]
name = "surface"
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#,
    )
    .expect("write surface.acaciadata");
    fs::write(
        project_dir.join("assets/materials/surface_inst.acaciadata"),
        r#"type = "acacia.material.materialinstance"
schema = 0
shader = "project://assets/materials/surface.acaciadata"

[properties]
tint = { color = { r = 0.25, g = 0.5, b = 0.75, a = 1.0 } }
"#,
    )
    .expect("write surface_inst.acaciadata");
    fs::write(project_dir.join("assets/note.txt"), b"initial").expect("write note.txt");
}

fn fixture_worker() -> std::path::PathBuf {
    std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker"),
    )
}

fn drive_queued_import(
    watcher: &mut ImportWatcher,
    session: &mut EditorSession,
    path: &str,
) -> super::ImportedAssetChanges {
    let mut accumulated = super::ImportedAssetChanges::default();
    watcher.queue_test_import(path);
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut saw_in_flight = false;
    loop {
        let update = watcher.tick(session, Instant::now());
        accumulated.extend(update.changes);
        if watcher.in_flight.is_some() {
            saw_in_flight = true;
        } else if saw_in_flight && !watcher.pending_imports.has_pending() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for background import of {path}"
        );
        std::thread::yield_now();
    }
    accumulated
}

fn asset_id(project_dir: &Path, path: &str) -> AssetId {
    ProjectImportStore::open(project_dir)
        .expect("open project import store")
        .registry()
        .lookup_by_path(path)
        .unwrap_or_else(|| panic!("expected registered asset at {path}"))
        .id()
}

fn error_console_entries(session: &EditorSession) -> Vec<acacia_editor::state::ConsoleEntry> {
    let snapshot = session.snapshot();
    console_entries_with_diagnostics(&snapshot)
        .into_iter()
        .filter(|entry| entry.level == ConsoleLevel::Error)
        .collect()
}

#[test]
fn import_watcher_propagates_downstream_material_changes_and_root_compile_diagnostics() {
    crate::initialize_editor_registry();
    let project_dir = tempfile::tempdir().expect("create project tempdir");
    let root = project_dir.path().canonicalize().expect("canonical project root");
    write_material_project(
        &root,
        "fn tint_scale(color: vec4<f32>) -> vec4<f32> { return color * 1.0; }\n",
    );

    let worker = fixture_worker();
    let (mut session, _) = EditorSession::open_project(&root, Some(&worker)).expect("open project");
    let mut watcher = build_import_watcher(&session).expect("build import watcher");
    assert!(session.snapshot().diagnostics.is_empty());
    assert!(error_console_entries(&session).is_empty());

    let common_id = asset_id(&root, "assets/shaders/common.wgsl");
    let surface_id = asset_id(&root, "assets/shaders/surface.wgsl");
    let ms_id = asset_id(&root, "assets/materials/surface.acaciadata");
    let mi_id = asset_id(&root, "assets/materials/surface_inst.acaciadata");
    let note_id = asset_id(&root, "assets/note.txt");

    // 1. Valid edit to #imported common.wgsl propagates changed IDs for downstream shader & materials.
    fs::write(
        root.join("assets/shaders/common.wgsl"),
        "fn tint_scale(color: vec4<f32>) -> vec4<f32> { return color * 0.5; }\n",
    )
    .expect("edit common.wgsl");
    let changes = drive_queued_import(&mut watcher, &mut session, "assets/shaders/common.wgsl");
    let changed_ids = changes.changed_ids();
    assert!(changed_ids.contains(&surface_id), "surface.wgsl must report changed");
    assert!(changed_ids.contains(&ms_id), "MaterialShader must report changed");
    assert!(changed_ids.contains(&mi_id), "MaterialInstance must report changed");
    assert!(session.snapshot().diagnostics.is_empty());

    // 2. Breaking common.wgsl attaches ONE root diagnostic (for common.wgsl) in Console and Inspector.
    fs::write(
        root.join("assets/shaders/common.wgsl"),
        "fn tint_scale(color: vec4<f32>) -> vec4<f32> { return unknown_var; }\n",
    )
    .expect("break common.wgsl");
    let _ = drive_queued_import(&mut watcher, &mut session, "assets/shaders/common.wgsl");
    let broken_snapshot = session.snapshot();
    assert_eq!(
        broken_snapshot.diagnostics.len(),
        1,
        "{:?}",
        broken_snapshot.diagnostics
    );
    assert_eq!(
        broken_snapshot.diagnostics[0].asset_id(),
        Some(common_id.to_string().as_str())
    );
    let broken_errors = error_console_entries(&session);
    assert_eq!(broken_errors.len(), 1, "{broken_errors:?}");
    assert!(broken_errors[0].message.contains("common.wgsl"));

    // Re-importing the unchanged broken shader does not duplicate diagnostics or emit spurious asset changes.
    let repeat_changes = drive_queued_import(&mut watcher, &mut session, "assets/shaders/common.wgsl");
    assert!(repeat_changes.is_empty(), "{repeat_changes:?}");
    assert_eq!(session.snapshot().diagnostics.len(), 1);
    assert_eq!(error_console_entries(&session).len(), 1);

    // 3. Editing an unrelated asset while common.wgsl is broken commits cleanly without duplicating diagnostics.
    fs::write(root.join("assets/note.txt"), b"edited while shader broken").expect("edit note.txt");
    let note_changes = drive_queued_import(&mut watcher, &mut session, "assets/note.txt");
    assert!(note_changes.changed_ids().contains(&note_id));
    let target = ImportTarget::default();
    assert_eq!(
        ProjectImportStore::open(&root)
            .unwrap()
            .read_output(&target, note_id)
            .unwrap()
            .unwrap(),
        b"edited while shader broken"
    );
    assert_eq!(session.snapshot().diagnostics.len(), 1);
    assert_eq!(error_console_entries(&session).len(), 1);

    // 4. Fixing common.wgsl clears the diagnostic from Inspector and Console and refreshes downstream materials.
    fs::write(
        root.join("assets/shaders/common.wgsl"),
        "fn tint_scale(color: vec4<f32>) -> vec4<f32> { return color * 0.25; }\n",
    )
    .expect("fix common.wgsl");
    let fix_changes = drive_queued_import(&mut watcher, &mut session, "assets/shaders/common.wgsl");
    let fix_changed_ids = fix_changes.changed_ids();
    assert!(fix_changed_ids.contains(&surface_id));
    assert!(fix_changed_ids.contains(&ms_id));
    assert!(fix_changed_ids.contains(&mi_id));
    assert!(session.snapshot().diagnostics.is_empty());
    assert!(error_console_entries(&session).is_empty());
}

#[test]
fn open_project_with_broken_wgsl_imports_unrelated_assets_and_reports_one_root_diagnostic() {
    crate::initialize_editor_registry();
    let project_dir = tempfile::tempdir().expect("create project tempdir");
    let root = project_dir.path().canonicalize().expect("canonical project root");
    write_material_project(
        &root,
        "fn tint_scale(color: vec4<f32>) -> vec4<f32> { return broken_on_open; }\n",
    );

    let worker = fixture_worker();
    let (session, _) = EditorSession::open_project(&root, Some(&worker)).expect("open project with broken shader");
    let common_id = asset_id(&root, "assets/shaders/common.wgsl");
    let note_id = asset_id(&root, "assets/note.txt");

    let target = ImportTarget::default();
    assert_eq!(
        ProjectImportStore::open(&root)
            .unwrap()
            .read_output(&target, note_id)
            .unwrap()
            .unwrap(),
        b"initial",
        "unrelated assets must still import on open when a shader is broken"
    );
    let snapshot = session.snapshot();
    assert_eq!(snapshot.diagnostics.len(), 1, "{:?}", snapshot.diagnostics);
    assert_eq!(snapshot.diagnostics[0].asset_id(), Some(common_id.to_string().as_str()));
    assert_eq!(error_console_entries(&session).len(), 1);
}
