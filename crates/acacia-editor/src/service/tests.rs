use super::*;
use crate::state::Node;
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, FieldDescriptor, FieldType,
};

#[test]
fn animation_and_timeline_service_modules_are_package_split() {
    let service_src = include_str!("../service.rs");
    let animation_src = include_str!("animation.rs");
    let timeline_src = include_str!("timeline.rs");

    assert!(
        service_src.contains(
            "#[cfg(feature = \"editor-package-acacia-animation\")]\n#[path = \"service/animation.rs\"]\nmod animation;"
        ) && service_src.contains(
            "#[cfg(feature = \"editor-package-acacia-timeline\")]\n#[path = \"service/timeline.rs\"]\nmod timeline;"
        ),
        "EditorService Animation and Timeline modules must compile behind separate package features"
    );
    for token in [
        "create_animation_clip",
        "animation_clip2d_set_sample_rate",
        "animation_clip3d_set_sample_rate",
        "animation_clip2d_set_key_duration",
    ] {
        assert!(
            animation_src.contains(token),
            "Animation service module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "Timeline service module must not own Animation method `{token}`"
        );
    }
    assert!(
        timeline_src.contains("create_timeline")
            && timeline_src.contains("timeline_add_track")
            && timeline_src.contains("timeline_remove_marker"),
        "Timeline service module must own Timeline asset and structure methods"
    );
}

fn audio_listener_service() -> (EditorService, String) {
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Audio Core");
    let mut listener = toml::Table::new();
    listener.insert("volume".to_string(), toml::Value::Float(1.0));
    node.components
        .insert("AudioListener".to_string(), toml::Value::Table(listener));

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);

    let mut service = EditorService::from_state(state);
    service.select_node(&node_id);
    (service, node_id)
}

#[test]
fn service_edits_component_field_and_reports_inspector_refresh() {
    let (mut service, _) = audio_listener_service();

    let result = service.set_selected_node_component_field("AudioListener", "volume", "0.5");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    let volume = service
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .unwrap()
        .value;
    assert_eq!(volume, "0.500");
}

#[test]
fn service_reports_failed_component_edit() {
    let (mut service, _) = audio_listener_service();

    let result = service.set_selected_node_component_field("AudioListener", "volume", "abc");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(service
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| entry.message.starts_with("Component edit blocked:")));
}

fn transform_service() -> (EditorService, String) {
    let node_id = uuid::Uuid::new_v4().to_string();
    let node = Node::new(node_id.clone(), "Player");

    let mut state = EditorState::default();
    state.set_nodes(vec![node]);

    let mut service = EditorService::from_state(state);
    service.select_node(&node_id);
    (service, node_id)
}

#[test]
fn service_edits_transform_field_and_supports_undo() {
    let (mut service, _) = transform_service();

    let result = service.set_selected_node_transform_field("position", "1, 2, 3");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
    let position = service
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Transform3D" && field.name == "Position")
        .unwrap()
        .value;
    assert_eq!(position, "1.000, 2.000, 3.000");

    // The edit is undoable: rewinding restores the original transform.
    assert!(service.snapshot().can_undo);
    service.undo();
    let restored = service
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Transform3D" && field.name == "Position")
        .unwrap()
        .value;
    assert_eq!(restored, "0.000, 0.000, 0.000");
}

#[test]
fn service_reports_failed_transform_edit() {
    let (mut service, _) = transform_service();

    let result = service.set_selected_node_transform_field("scale", "1, nope, 3");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    // The invalid edit must not mutate the node.
    let scale = service
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Transform3D" && field.name == "Scale")
        .unwrap()
        .value;
    assert_eq!(scale, "1.000, 1.000, 1.000");
    assert!(service
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| entry.message.starts_with("Transform edit blocked:")));
}

#[test]
fn service_clear_selection_drops_active_node_and_refreshes() {
    let (mut service, node_id) = transform_service();
    assert_eq!(service.snapshot().selected_node_id, node_id);

    let result = service.clear_selection();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(service.snapshot().selected_node_id.is_empty());
    // The Escape shortcut routes through this, so it must repaint the world,
    // assets, and inspector surfaces that show the (now empty) selection.
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
}

#[test]
fn service_runs_queued_noop_jobs() {
    let mut service = EditorService::new();
    let job_id = service.enqueue_job_request(EditorJobRequest::new(
        EditorJobKind::Custom("noop".to_string()),
        "No-op",
    ));

    let result = service.run_next_job();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(service.jobs()[0].id, job_id);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
    assert_eq!(service.jobs()[0].progress_percent, 100);
}

#[test]
fn service_run_job_executes_save_world_operation() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    service.select_node(&root_id);
    service.rename_selected_node("Player");
    let job_id = service.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::SaveWorld, "Save world")
            .with_operation(EditorJobOperation::SaveWorld),
    );

    let result = service.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Jobs));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
    assert!(!service.snapshot().is_world_dirty);

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn service_run_job_reports_operation_failures() {
    let mut service = EditorService::new();
    let job_id = service.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::SaveWorld, "Save world")
            .with_operation(EditorJobOperation::SaveWorld),
    );

    let result = service.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Failed);
    assert_eq!(
        service.jobs()[0].error_kind,
        Some(EditorCommandErrorKind::Project)
    );
}

#[test]
fn service_run_job_respects_cancelled_jobs() {
    let mut service = EditorService::new();
    let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    service.start_job(job_id);
    service.cancel_job(job_id);

    let result = service.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Cancelled);
}

#[test]
fn service_imports_and_reimports_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/data.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();

    let imported = service.import_asset("assets/custom/data.txt");

    assert_eq!(imported.status, EditorCommandStatus::Succeeded);
    let asset = service
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/data.txt")
        .unwrap();
    assert_eq!(asset.kind, "TextAsset");
    assert_eq!(
        asset.lifecycle_state,
        crate::state::AssetLifecycleState::Imported
    );
    assert!(project_dir
        .join(".acacia-cache/imports")
        .join("desktop")
        .join(format!("{}.bin", asset.id))
        .exists());

    std::fs::write(&asset_path, "changed").unwrap();
    service.refresh_assets();
    let stale = service
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/data.txt")
        .unwrap();
    assert_eq!(
        stale.lifecycle_state,
        crate::state::AssetLifecycleState::ImportStale
    );

    let reimported = service.reimport_asset(&stale.id);
    assert_eq!(reimported.status, EditorCommandStatus::Succeeded);
    let refreshed = service
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/data.txt")
        .unwrap();
    assert_eq!(
        refreshed.lifecycle_state,
        crate::state::AssetLifecycleState::Imported
    );
}

#[test]
fn service_creates_asset_folder_on_disk() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    let result = service.create_asset_folder("textures", "ui");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.message, "Created asset folder textures/ui.");
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert!(project_dir.join("assets/textures/ui").is_dir());
}

#[test]
fn service_create_asset_folder_into_root_creates_named_folder() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    let result = service.create_asset_folder("", "headless");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.message, "Created asset folder headless.");
    assert!(project_dir.join("assets/headless").is_dir());
}

#[test]
fn service_create_asset_folder_rejects_empty_name() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    let result = service.create_asset_folder("", "");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert_eq!(result.message, "Asset folder path cannot be empty.");
}

#[test]
fn service_create_asset_folder_rejects_traversal_segments() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    let result = service.create_asset_folder("textures", "..");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert!(result.message.starts_with("Invalid asset folder path"));
}

#[test]
fn service_create_asset_folder_requires_open_project() {
    let mut service = EditorService::new();

    let result = service.create_asset_folder("", "headless");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Project));
    assert_eq!(result.message, "No project is open.");
}

#[test]
fn service_runs_import_asset_jobs() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/job.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "job").unwrap();
    let job_id = service.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::ImportAssets, "Import job asset").with_operation(
            EditorJobOperation::ImportAsset("assets/custom/job.txt".to_string()),
        ),
    );

    let result = service.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
    assert!(service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/job.txt"
            && asset.lifecycle_state == crate::state::AssetLifecycleState::Imported));
}

#[test]
fn service_reimports_stale_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/stale.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    service.import_asset("assets/custom/stale.txt");

    std::fs::write(&asset_path, "changed").unwrap();
    service.refresh_assets();
    let result = service.reimport_stale_assets();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/stale.txt"
            && asset.lifecycle_state == crate::state::AssetLifecycleState::Imported));
}

#[test]
fn service_undo_redo_restores_renamed_asset_files() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "player").unwrap();
    service.register_asset("assets/custom/player.txt");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();

    let renamed = service.rename_asset(&asset_id, "hero.txt");
    assert_eq!(renamed.status, EditorCommandStatus::Succeeded);
    assert!(!project_dir.join("assets/custom/player.txt").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/hero.txt")).unwrap(),
        "player"
    );

    let undone = service.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert!(project_dir.join("assets/custom/player.txt").exists());
    assert!(!project_dir.join("assets/custom/hero.txt").exists());
    assert!(service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.txt"));

    let redone = service.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert!(project_dir.join("assets/custom/hero.txt").exists());
    assert!(!project_dir.join("assets/custom/player.txt").exists());
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn asset_journal_matches_transaction_id_not_duplicate_label() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let css_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel { color: white; }\n").unwrap();
    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .unwrap()
        .id
        .clone();

    let first = project::edit_css_stylesheet_field_journaled(
        &mut service.state,
        &asset_id,
        "decl:0:0",
        "#aaa",
    )
    .unwrap();
    let second = project::edit_css_stylesheet_field_journaled(
        &mut service.state,
        &asset_id,
        "decl:0:0",
        "#bbb",
    )
    .unwrap();
    assert_eq!(first.label, second.label);
    assert_ne!(first.transaction_id, second.transaction_id);
    assert_eq!(
        service.state.next_undo_transaction_id(),
        Some(second.transaction_id)
    );

    // Simulate a missing latest filesystem entry. Label matching would replay
    // `first` here because the labels are identical; id matching must refuse it.
    let mut journal = AssetOperationJournal::default();
    journal.push(first);
    assert!(journal
        .undo_if_matches(Some(second.transaction_id))
        .unwrap()
        .is_none());
    assert!(std::fs::read_to_string(&css_file).unwrap().contains("#bbb"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn asset_undo_returns_replay_metadata_for_document_reload() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let css_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel { color: white; }\n").unwrap();
    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .unwrap()
        .id
        .clone();

    let edited = service.set_css_stylesheet_field(&asset_id, "decl:0:0", "#aaa");
    assert_eq!(edited.status, EditorCommandStatus::Succeeded);

    let undone = service.undo();
    let replay = undone.history_replay.unwrap();
    assert_eq!(
        replay.label,
        format!("Edit CSS stylesheet {asset_id}.decl:0:0")
    );
    assert_eq!(replay.affected_asset_ids, vec![asset_id.parse().unwrap()]);
    assert!(replay.affected_paths.contains(&css_file));
    assert!(std::fs::read_to_string(&css_file)
        .unwrap()
        .contains("white"));

    let redone = service.redo();
    let redo_replay = redone.history_replay.unwrap();
    assert_eq!(redo_replay.transaction_id, replay.transaction_id);
    assert_eq!(redo_replay.affected_asset_ids, replay.affected_asset_ids);
    assert_eq!(redo_replay.affected_paths, replay.affected_paths);
    assert!(std::fs::read_to_string(&css_file).unwrap().contains("#aaa"));
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn service_undo_redo_timeline_track_and_clip_edits() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let (created, path) = service.create_timeline("Shot", 8.0);
    assert_eq!(created.status, EditorCommandStatus::Succeeded);
    let path = path.unwrap();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let source = project_dir.join(&path);

    // Count tracks and clips straight from the source file, so the assertions
    // exercise the journaled filesystem undo without depending on the asset
    // selection (re-selecting would push its own undo command).
    let counts = |src: &std::path::Path| -> (usize, usize) {
        let table = std::fs::read_to_string(src)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        let tracks = table.get("tracks").and_then(toml::Value::as_array);
        let track_count = tracks.map_or(0, Vec::len);
        let clip_count = tracks.map_or(0, |tracks| {
            tracks
                .iter()
                .filter_map(toml::Value::as_table)
                .map(|track| {
                    track
                        .get("clips")
                        .and_then(toml::Value::as_array)
                        .map_or(0, Vec::len)
                })
                .sum()
        });
        (track_count, clip_count)
    };

    let added_track = service.timeline_add_track(&asset_id, "Hero", "TransformPosition");
    assert_eq!(added_track.status, EditorCommandStatus::Succeeded);
    assert!(added_track
        .refresh_hints
        .contains(&EditorRefreshHint::History));
    assert_eq!(counts(&source), (1, 0));
    let track_id = {
        let table = std::fs::read_to_string(&source)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        table["tracks"].as_array().unwrap()[0].as_table().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let added_clip = service.timeline_add_clip(&asset_id, &track_id, 1.0, 2.0);
    assert_eq!(added_clip.status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 1));

    // Undo unwinds the clip, then the track, through the asset journal in
    // lockstep with the engine command history.
    assert_eq!(service.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 0));
    assert_eq!(service.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (0, 0));

    // Redo re-applies the track, then the clip.
    assert_eq!(service.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 0));
    assert_eq!(service.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 1));
}

#[test]
fn service_noop_asset_move_does_not_block_previous_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "player").unwrap();
    service.register_asset("assets/custom/player.txt");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();

    let renamed = service.rename_asset(&asset_id, "hero.txt");
    assert_eq!(renamed.status, EditorCommandStatus::Succeeded);
    let moved = service.move_asset(&asset_id, "assets/custom/hero.txt");
    assert_eq!(moved.status, EditorCommandStatus::NoOp);

    let undone = service.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert!(project_dir.join("assets/custom/player.txt").exists());
    assert!(!project_dir.join("assets/custom/hero.txt").exists());
    assert!(service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.txt"));
}

#[test]
fn service_undo_redo_restores_deleted_asset_files() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/delete-me.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "delete-me").unwrap();
    service.register_asset("assets/custom/delete-me.txt");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/delete-me.txt")
        .unwrap()
        .id
        .clone();

    let deleted = service.delete_asset(&asset_id);
    assert_eq!(deleted.status, EditorCommandStatus::Succeeded);
    assert!(!asset_path.exists());
    assert!(!service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/delete-me.txt"));

    let undone = service.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert_eq!(std::fs::read_to_string(&asset_path).unwrap(), "delete-me");
    assert!(service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/delete-me.txt"));

    let redone = service.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert!(!asset_path.exists());
}

#[test]
fn service_asset_undo_conflicts_leave_state_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/conflict.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "original").unwrap();
    service.register_asset("assets/custom/conflict.txt");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/conflict.txt")
        .unwrap()
        .id
        .clone();

    service.delete_asset(&asset_id);
    std::fs::write(&asset_path, "conflict").unwrap();
    let undone = service.undo();

    assert_eq!(undone.status, EditorCommandStatus::Failed);
    assert_eq!(std::fs::read_to_string(&asset_path).unwrap(), "conflict");
    assert!(!service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/conflict.txt"));
}

#[test]
fn service_jobs_track_queue_progress_and_completion() {
    let mut service = EditorService::new();

    let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    assert_eq!(job_id.as_u64(), 1);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Queued);

    let started = service.start_job(job_id);
    assert_eq!(started.status, EditorCommandStatus::Succeeded);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Running);

    let progressed = service.update_job_progress(job_id, 42, "Compiling scripts.");
    assert_eq!(progressed.status, EditorCommandStatus::Succeeded);
    assert_eq!(service.jobs()[0].progress_percent, 42);
    assert_eq!(service.jobs()[0].message, "Compiling scripts.");

    let completed = service.complete_job(job_id, "Scripts built.");
    assert_eq!(completed.status, EditorCommandStatus::Succeeded);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Succeeded);
    assert_eq!(service.jobs()[0].progress_percent, 100);
    assert_eq!(service.jobs()[0].message, "Scripts built.");
}

#[test]
fn service_jobs_report_missing_and_terminal_transitions() {
    let mut service = EditorService::new();
    let missing = service.start_job(EditorJobId(404));
    assert_eq!(missing.status, EditorCommandStatus::Failed);
    assert_eq!(missing.error_kind, Some(EditorCommandErrorKind::Validation));

    let job_id = service.enqueue_job(EditorJobKind::ImportAssets, "Import assets");
    let cancelled = service.cancel_job(job_id);
    assert_eq!(cancelled.status, EditorCommandStatus::Succeeded);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Cancelled);

    let restart = service.start_job(job_id);
    assert_eq!(restart.status, EditorCommandStatus::NoOp);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Cancelled);
}

#[test]
fn service_jobs_capture_failures() {
    let mut service = EditorService::new();
    let job_id = service.enqueue_job(EditorJobKind::Custom("scan".to_string()), "Scan assets");

    let failed = service.fail_job(
        job_id,
        EditorCommandErrorKind::ExternalTool,
        "Scanner failed.",
    );

    assert_eq!(failed.status, EditorCommandStatus::Failed);
    assert_eq!(service.jobs()[0].status, EditorJobStatus::Failed);
    assert_eq!(
        service.jobs()[0].error_kind,
        Some(EditorCommandErrorKind::ExternalTool)
    );
    assert_eq!(service.jobs()[0].message, "Scanner failed.");
}

#[test]
fn prepare_build_scripts_params_uses_open_project_dir() {
    let params = project::prepare_build_scripts_params("/tmp/example-project")
        .expect("a non-empty path should prepare params");
    assert_eq!(
        params.project_dir,
        std::path::PathBuf::from("/tmp/example-project")
    );
}

#[test]
fn prepare_build_scripts_params_rejects_no_open_project() {
    let err =
        project::prepare_build_scripts_params("").expect_err("an empty path means no open project");
    assert!(matches!(err, EditorProjectError::NoOpenProject));
}

#[test]
fn apply_script_build_result_success_marks_scripts_saved_and_reports_info() {
    let mut state = EditorState::default();
    state.mark_scripts_dirty();
    assert!(state.snapshot().are_scripts_dirty);
    let mut service = EditorService::from_state(state);

    let outcome = project::BuildOutcome {
        output_dir: std::path::PathBuf::from("/tmp/out"),
        behaviors: vec![crate::state::ScriptBehaviorEntry {
            full_name: "Game.Player".to_string(),
            simple_name: "Player".to_string(),
            type_id: 7,
            callback_mask: 0,
            dimension: crate::state::ScriptDimension::General,
            fields: Vec::new(),
        }],
        reference_metadata: crate::state::SerializedReferenceEditorMetadata::from_field_map(
            &acacia_scripting_core::field_map::FieldMapResource::new(),
        ),
        info_message: "C# scripts built to /tmp/out.".to_string(),
        descriptor_warning: None,
        script_assembly_path: std::path::PathBuf::from("/tmp/out/GameAssembly.dll"),
    };
    let result = service.apply_script_build_result(Ok(outcome));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    let snapshot = service.snapshot();
    assert!(!snapshot.are_scripts_dirty);
    assert!(snapshot.console_entries.iter().any(
        |entry| entry.source == "scripting" && entry.message == "C# scripts built to /tmp/out."
    ));
    assert_eq!(snapshot.script_behaviors.len(), 1);
    assert_eq!(snapshot.script_behaviors[0].simple_name, "Player");
}

#[test]
fn apply_script_build_result_surfaces_descriptor_warning() {
    // A successful build that produced behaviours but no usable field
    // descriptors must still warn the user (not silently show field-less
    // scripts), alongside the success info line.
    let mut service = EditorService::new();
    let outcome = project::BuildOutcome {
        output_dir: std::path::PathBuf::from("/tmp/out"),
        behaviors: Vec::new(),
        reference_metadata: crate::state::SerializedReferenceEditorMetadata::from_field_map(
            &acacia_scripting_core::field_map::FieldMapResource::new(),
        ),
        info_message: "C# scripts built to /tmp/out.".to_string(),
        descriptor_warning: Some(
            "script field descriptors (descriptor_manifest.json) were not found; run \
                 Build Scripts."
                .to_string(),
        ),
        script_assembly_path: std::path::PathBuf::from("/tmp/out/GameAssembly.dll"),
    };
    let result = service.apply_script_build_result(Ok(outcome));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let snapshot = service.snapshot();
    assert!(snapshot.console_entries.iter().any(|entry| {
        entry.source == "scripting"
            && entry.level == crate::state::ConsoleLevel::Warn
            && entry.message.contains("descriptor_manifest.json")
    }));
}

#[test]
fn apply_script_build_result_failure_reports_error() {
    let mut service = EditorService::new();
    let result = service.apply_script_build_result(Err(EditorProjectError::DotnetBuildFailed(
        "boom".to_string(),
    )));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(
        result.error_kind,
        Some(EditorCommandErrorKind::ExternalTool)
    );
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(service.snapshot().console_entries.iter().any(|entry| {
        entry.source == "scripting" && entry.message.starts_with("Script build failed:")
    }));
}

#[test]
fn clear_finished_jobs_retains_active_and_drops_terminal() {
    let mut service = EditorService::new();
    let queued = service.enqueue_job(EditorJobKind::BuildScripts, "Queued build");
    let running = service.enqueue_job(EditorJobKind::SaveWorld, "Running save");
    service.start_job(running);
    let done = service.enqueue_job(EditorJobKind::ImportAssets, "Done import");
    service.start_job(done);
    service.complete_job(done, "Imported.");
    let failed = service.enqueue_job(EditorJobKind::Custom("scan".to_string()), "Failed scan");
    service.start_job(failed);
    service.fail_job(failed, EditorCommandErrorKind::ExternalTool, "Boom.");

    assert_eq!(service.jobs().len(), 4);
    let result = service.clear_finished_jobs();
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Jobs));

    let remaining: Vec<EditorJobId> = service.jobs().iter().map(|job| job.id).collect();
    assert_eq!(remaining, vec![queued, running]);
    // The parallel job-operation list is trimmed in lockstep with the queue.
    let snapshot = service.snapshot();
    assert_eq!(snapshot.jobs.len(), 2);
}

#[test]
fn snapshot_includes_live_jobs() {
    let mut service = EditorService::new();
    assert!(service.snapshot().jobs.is_empty());
    let job_id = service.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    let snapshot = service.snapshot();
    assert_eq!(snapshot.jobs.len(), 1);
    assert_eq!(snapshot.jobs[0].id, job_id);
    assert_eq!(snapshot.jobs[0].kind, EditorJobKind::BuildScripts);
    assert_eq!(snapshot.jobs[0].status, EditorJobStatus::Queued);
}

#[test]
fn service_create_edit_save_and_reopen_round_trip() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();

    service.select_node(&root_id);
    let result = service.rename_selected_node("Player");
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(service.snapshot().is_world_dirty);

    let result = service.save_world();
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(!service.snapshot().is_world_dirty);

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn service_reports_failed_asset_registration() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    let result = service.register_asset("../outside.asset");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Asset));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(service.snapshot().console_entries.iter().any(|entry| {
        entry.source == "assets" && entry.message.starts_with("Asset register failed:")
    }));
}

#[test]
fn service_reports_noop_for_empty_inspector_flush() {
    let mut service = EditorService::new();

    let result = service.flush_selected_node_inspector("", "", "", "");

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert!(!result.is_success());
}

#[test]
fn service_reparents_node_and_reports_refresh_hints() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    service.create_node();
    let first_child = service.snapshot().selected_node_id.clone();
    service.select_node(&root_id);
    service.create_node();
    let second_child = service.snapshot().selected_node_id.clone();

    let result = service.reparent_node(&second_child, Some(&first_child));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    let child = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == second_child)
        .unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(first_child.as_str()));
}

#[test]
fn service_reparent_to_current_parent_is_noop() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    service.select_node(&root_id);
    service.create_node();
    let child_id = service.snapshot().selected_node_id.clone();

    let result = service.reparent_node(&child_id, Some(&root_id));

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert!(!result.is_success());
}

#[test]
fn service_reparent_under_self_reports_validation_failure() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.create_node();
    let child_id = service.snapshot().selected_node_id.clone();

    let result = service.reparent_node(&child_id, Some(&child_id));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
}

/// A two-component manifest mirroring the preset path's needs. `create_project`
/// supplies a world document + default world but no component manifest (the
/// shell/CLI inject the built-in manifest at startup), so preset tests must
/// register the descriptors they reference here.
fn preset_service() -> (EditorService, usize) {
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        ComponentDescriptor::new(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        )
    }
    let mut manifest = DescriptorManifest::new();
    manifest
        .components
        .push(descriptor("acacia.render3d.MeshFilter3D", "MeshFilter3D"));
    manifest.components.push(descriptor(
        "acacia.render3d.MeshRenderer3D",
        "MeshRenderer3D",
    ));

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.set_component_manifest(manifest);
    let before = service.snapshot().nodes.len();
    (service, before)
}

#[test]
fn service_creates_typed_preset_node_with_create_hints() {
    let (mut service, before) = preset_service();

    let (result, node_id) = service.create_node_with_preset(
        "Mesh",
        &["MeshFilter3D", "MeshRenderer3D"],
        NodeDimension::D3,
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    // Same hint set as bare create.
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::History));

    let node_id = node_id.expect("preset create returns the new node id");
    assert_eq!(service.snapshot().nodes.len(), before + 1);
    assert_eq!(service.snapshot().selected_node_id, node_id);
    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert!(node.components.contains_key("MeshFilter3D"));
    assert!(node.components.contains_key("MeshRenderer3D"));
}

#[test]
fn service_typed_preset_with_unknown_component_fails_without_mutating() {
    let (mut service, before) = preset_service();

    let (result, node_id) =
        service.create_node_with_preset("Broken", &["NotAComponent"], NodeDimension::D3);

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
    assert!(node_id.is_none());
    assert_eq!(service.snapshot().nodes.len(), before);
}

// Like `preset_service`, but also keeps the backing `TempDir` alive for the
// caller: this composed action, unlike the bare preset paths above, writes
// the primitive-mesh asset to disk, so the project directory must still
// exist when the test runs (a bare `preset_service()` call drops its
// `TempDir` -- and deletes the directory -- the moment it returns).
fn preset_service_with_temp_dir() -> (tempfile::TempDir, EditorService, usize) {
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        ComponentDescriptor::new(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        )
    }
    let mut manifest = DescriptorManifest::new();
    manifest
        .components
        .push(descriptor("acacia.render3d.MeshFilter3D", "MeshFilter3D"));
    manifest.components.push(descriptor(
        "acacia.render3d.MeshRenderer3D",
        "MeshRenderer3D",
    ));

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.set_component_manifest(manifest);
    let before = service.snapshot().nodes.len();
    (temp, service, before)
}

#[test]
fn service_create_primitive_mesh_node_creates_asset_and_referencing_node() {
    // Finding E9's mesh-primitive track: a bare MeshFilter3D+MeshRenderer3D
    // preset would create a node whose Mesh field defaults to empty (no
    // mechanism seeds an AssetRef field from a just-created asset), so it
    // would render invisible. `create_primitive_mesh_node` composes asset
    // creation with a node that already references it.
    let (_temp, mut service, before) = preset_service_with_temp_dir();

    let (result, node_id) = service.create_primitive_mesh_node("cube", "Cube");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("composed create returns the new node id");
    assert_eq!(service.snapshot().nodes.len(), before + 1);

    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(toml::Value::as_table)
        .expect("mesh filter component table");
    let mesh_asset_id = filter
        .get("Mesh")
        .and_then(toml::Value::as_str)
        .expect("Mesh field must be seeded with the created asset id")
        .to_string();

    assert!(
        service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.id == mesh_asset_id && asset.kind == "Mesh"),
        "the node's Mesh field must reference an asset that actually exists"
    );
}

#[test]
fn service_create_primitive_mesh_node_fails_without_a_node_when_the_asset_write_fails() {
    let (_temp, mut service, before) = preset_service_with_temp_dir();

    // An unsupported shape fails at the asset-creation step; no node should be
    // created (the composed action is not "half done").
    let (result, node_id) = service.create_primitive_mesh_node("dodecahedron", "Weird");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(node_id.is_none());
    assert_eq!(service.snapshot().nodes.len(), before);
}

#[test]
fn service_create_mesh_node_for_existing_asset_references_the_asset_without_authoring_one() {
    // Drag-to-instantiate fallback (C4): the dropped mesh/model asset already
    // lives on disk, so the service builds ONLY the referencing node -- unlike
    // `create_primitive_mesh_node`, it must not author a new asset.
    let (_temp, mut service, before) = preset_service_with_temp_dir();
    let before_assets = service.snapshot().assets.len();

    let (result, node_id) =
        service.create_mesh_node_for_existing_asset("Hero", "already-imported-mesh");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("fallback create returns the new node id");
    assert_eq!(service.snapshot().nodes.len(), before + 1);
    // No asset was created -- the referenced id is the dropped asset's own.
    assert_eq!(service.snapshot().assets.len(), before_assets);

    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(toml::Value::as_table)
        .expect("mesh filter component table");
    assert_eq!(
        filter.get("Mesh").and_then(toml::Value::as_str),
        Some("already-imported-mesh"),
    );
}

#[test]
fn service_create_mesh_node_for_existing_asset_at_seeds_the_drop_position() {
    let (_temp, mut service, before) = preset_service_with_temp_dir();

    let (result, node_id) = service.create_mesh_node_for_existing_asset_at(
        "Hero",
        "already-imported-mesh",
        [4.0, 5.0, 6.0],
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("fallback create returns the new node id");
    assert_eq!(service.snapshot().nodes.len(), before + 1);

    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert_eq!(node.position, [4.0, 5.0, 6.0]);
}

// -- Project-settings service surface ---------------------------------

fn player_settings_categories() -> Vec<crate::settings_fields::SettingsCategory> {
    use acacia_app::{
        SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection,
    };
    vec![crate::settings_fields::SettingsCategory::new(
        "player",
        "Player",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Window".to_string(),
                fields: vec![SettingsFieldDef {
                    key: "default_width".to_string(),
                    label: "Default Width".to_string(),
                    field_type: SettingsFieldType::Int,
                    tooltip: None,
                    range: None,
                    variants: None,
                }],
            }],
        },
    )
    .with_scope(SettingsScope::Player)]
}

#[test]
fn with_settings_categories_injects_inspector_sections() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut service = service.with_settings_categories(player_settings_categories());

    service.select_project_settings();
    let snapshot = service.snapshot();
    assert_eq!(snapshot.inspector_target_type, "project-settings");
    assert_eq!(snapshot.inspector_sections.len(), 1);
    assert_eq!(snapshot.inspector_sections[0].title, "Player");
}

#[test]
fn service_set_project_setting_writes_and_undo_restores() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.set_settings_categories(player_settings_categories());
    // A fresh project already scaffolds settings/player/player.acaciadata, so
    // this edit rewrites an existing file; undo restores its prior bytes.
    let path = project_dir.join("settings/player/player.acaciadata");
    let before = std::fs::read(&path).unwrap();

    let result = service.set_project_setting("player/default_width", "2560");
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let after_edit = std::fs::read(&path).unwrap();
    assert!(String::from_utf8_lossy(&after_edit).contains("default_width = 2560"));
    assert_ne!(after_edit, before);

    let undone = service.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    let replay = undone.history_replay.as_ref().unwrap();
    assert!(replay.affected_asset_ids.is_empty());
    assert_eq!(replay.affected_paths, vec![path.clone()]);
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // Redo re-applies the edit.
    let redone = service.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert_eq!(std::fs::read(&path).unwrap(), after_edit);
}

#[test]
fn service_set_project_setting_noop_when_value_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.set_settings_categories(player_settings_categories());

    service.set_project_setting("player/default_width", "1600");
    let again = service.set_project_setting("player/default_width", "1600");
    assert_eq!(again.status, EditorCommandStatus::NoOp);
}

#[test]
fn service_animation_clip2d_timing_edit_rewrites_asset_and_refreshes_surfaces() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip2D\"\n\
             schema = \"acacia.animation_clip_2d.v1\"\n\
             name = \"idle\"\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\n\
             [[frames]]\n\
             sprite = \"sprites/hero.png#sprite/idle0\"\n",
    )
    .unwrap();
    let registered = service.register_asset(relative_path);
    assert_eq!(registered.status, EditorCommandStatus::Succeeded);
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .expect("registered animation asset")
        .id
        .clone();
    service.select_asset(&asset_id);

    let result = service.animation_clip2d_set_sample_rate(&asset_id, "12");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(std::fs::read_to_string(&source)
        .unwrap()
        .contains("frame_duration = 0.08333333333333333"));
}

#[cfg(feature = "editor-package-acacia-animation")]
#[test]
fn service_animation_clip3d_sample_rate_edit_rewrites_asset_and_refreshes_surfaces() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let relative_path = "assets/animations/move.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip3D\"\n\
             schema = \"acacia.animation_clip_3d.v1\"\n\
             duration = 1.0\n\
             sample_rate = 24.0\n\
             loop_mode = \"Loop\"\n",
    )
    .unwrap();
    let registered = service.register_asset(relative_path);
    assert_eq!(registered.status, EditorCommandStatus::Succeeded);
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .expect("registered animation asset")
        .id
        .clone();
    service.select_asset(&asset_id);

    let result = service.animation_clip3d_set_sample_rate(&asset_id, "48");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(std::fs::read_to_string(&source)
        .unwrap()
        .contains("sample_rate = 48.0"));
}

#[test]
fn import_lock_serializes_concurrent_registry_writes() {
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::thread;

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    // The accessor hands out the one shared lock (the same allocation on every
    // call), and it is the same lock the service's manual-import path takes
    // internally (`import_asset_with_options`). The background auto-import worker
    // is handed a clone of this exact `Arc`.
    let lock = service.import_lock();
    assert!(
        Arc::ptr_eq(&lock, &service.import_lock()),
        "import_lock() must return the one shared lock, not a fresh one"
    );

    let custom = project_dir.join("assets/custom");
    std::fs::create_dir_all(&custom).unwrap();
    let worker_names: Vec<String> = (0..8).map(|i| format!("asset_{i}.txt")).collect();
    for name in &worker_names {
        std::fs::write(custom.join(name), format!("payload-{name}")).unwrap();
    }
    std::fs::write(custom.join("main.txt"), "payload-main").unwrap();

    // Import every worker file concurrently through the worker's exact critical
    // section (headless import bracketed by the shared lock), while the main
    // thread simultaneously imports its own file through the service (which takes
    // the same lock internally). Each import is a read-modify-write of the single
    // `assets.registry`; without the shared lock these would clobber one another
    // (last-writer-wins) and lose entries. Serialized, every write must land.
    //
    // Note (honest): a single passing run demonstrates the locked path preserves
    // all writes; it cannot by itself prove the unlocked path would fail (that is
    // inherently racy). The guarantee rests on the shared-lock structure asserted
    // above plus this end-to-end completeness check.
    let mut handles = Vec::new();
    for name in &worker_names {
        let project_dir = project_dir.clone();
        let lock = Arc::clone(&lock);
        let rel = format!("assets/custom/{name}");
        handles.push(thread::spawn(move || {
            let source_file = project_dir.join(&rel);
            let _guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
            crate::project::import_project_file_headless(
                &project_dir,
                &source_file,
                crate::project::ProjectImportOptions::new(true),
            )
            .unwrap();
        }));
    }
    // Contends on the same lock as the workers, exercising service <-> worker
    // serialization rather than only worker <-> worker.
    let main_import = service.import_asset("assets/custom/main.txt");
    assert_eq!(main_import.status, EditorCommandStatus::Succeeded);
    for handle in handles {
        handle.join().unwrap();
    }

    // Reopen from disk: every concurrently-imported asset survived in the
    // registry as an imported entry.
    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    let imported: HashSet<String> = reopened
        .snapshot()
        .assets
        .into_iter()
        .filter(|asset| asset.lifecycle_state == crate::state::AssetLifecycleState::Imported)
        .map(|asset| asset.path)
        .collect();
    for name in worker_names
        .iter()
        .chain(std::iter::once(&"main.txt".to_string()))
    {
        let rel = format!("assets/custom/{name}");
        assert!(
            imported.contains(&rel),
            "{rel} should be imported and present in the registry after concurrent writes"
        );
    }
}
