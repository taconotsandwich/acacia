use acacia_asset::registry::AssetRegistry;
use acacia_asset::{
    ImportStage, ImporterCatalog, ImporterCatalogEntry, ImporterDeclaration,
    ImporterImplementation, ImporterMetadata, ImporterSettingsSchema,
};
use acacia_editor::project::{
    create_project_into_state, get_project_asset_by_path, import_project_asset,
};

use super::*;

#[path = "animation/sprite.rs"]
mod sprite;

fn test_importer_catalog(
    importer_id: &str,
    extension: &str,
    stage: ImportStage,
) -> ImporterCatalog {
    let declaration = ImporterDeclaration::new(
        ImporterMetadata::new(
            importer_id,
            "test-catalog",
            "acacia-core",
            [extension],
            stage,
        ),
        ImporterSettingsSchema::empty(),
    )
    .expect("construct test importer declaration");
    let entry = ImporterCatalogEntry::new(
        declaration,
        ImporterImplementation::BuiltIn,
        "acacia-test-engine",
    )
    .expect("construct test importer catalog entry");
    ImporterCatalog::new(vec![entry]).expect("construct test importer catalog")
}

fn write_test_registry(project_dir: &std::path::Path, registry: &AssetRegistry) {
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    *write.registry_mut() = registry.clone();
    write.commit().unwrap();
}

fn enable_test_engine_package(project_dir: &std::path::Path, package: &str) {
    let manifest_path = project_dir.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
}

#[test]
fn animation_clip3d_asset_exposes_engine_clip_section() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let asset_path = project_dir.join("assets/animations/idle.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        "type = \"acacia.animation3d.animationclip3d\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 2.5\n\
         sample_rate = 24.0\n\
         loop_mode = \"Once\"\n",
    )
    .unwrap();

    let rows = animation_clip_inspector_fields(&project_dir, "assets/animations/idle.acaciadata");
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Status")
            .unwrap()
            .value,
        "Editable animation clip"
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Duration")
            .unwrap()
            .value,
        "2.5 s"
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Sample Rate")
            .unwrap()
            .value,
        "24 Hz"
    );
}

#[test]
fn selected_animation_view_opens_empty_animation_clip3d() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path =
        create_animation_clip_asset(&service, &mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&service, &state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.asset_name, "Idle.acaciadata");
    assert_eq!(view.context_label, "Animation Clip3D");
    assert!(view.editable);
    assert_eq!(view.duration, 2.5);
    assert!(view.status_label.contains("0 bone tracks"));
    assert_eq!(view.sample_rate, 24.0);
    assert_eq!(view.clip_kind, "acacia.animation3d.animationclip3d");
    assert_eq!(view.lanes.len(), 2);
    assert_eq!(view.lanes[0].group, "Skeleton");
    assert_eq!(view.lanes[0].name, "Bone Tracks");
    assert!(view.lanes[0].keys.is_empty());
    assert_eq!(view.lanes[1].group, "Curves");
}

#[test]
fn selected_animation_view_opens_animation_clip3d_curve_keys() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-animation3d");
    service.reload_importers().unwrap();

    let relative_path = "assets/animations/Move.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation3d.animationclip3d\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 1.0\n\
         sample_rate = 30.0\n\
         loop_mode = \"Loop\"\n\n\
         [[tracks]]\n\
         bone_index = 0\n\n\
         [tracks.translations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0]\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 1.0\n\
         value = [2.0, 0.0, 0.0]\n\n\
         [tracks.rotations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.rotations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0, 1.0]\n\n\
         [[tracks.rotations.keyframes]]\n\
         time = 1.0\n\
         value = [0.0, 0.0, 0.7071068, 0.7071068]\n\n\
         [tracks.scales]\n\
         interpolation = \"Step\"\n\n\
         [[tracks.scales.keyframes]]\n\
         time = 0.0\n\
         value = [1.0, 1.0, 1.0]\n\n\
         [[tracks.scales.keyframes]]\n\
         time = 1.0\n\
         value = [1.5, 1.5, 1.5]\n\n\
         [[morph_tracks]]\n\
         target_name = \"Smile\"\n\n\
         [morph_tracks.weights]\n\
         interpolation = \"Linear\"\n\n\
         [[morph_tracks.weights.keyframes]]\n\
         time = 0.0\n\
         value = 0.0\n\n\
         [[morph_tracks.weights.keyframes]]\n\
         time = 1.0\n\
         value = 1.0\n",
    )
    .unwrap();
    let asset_id = import_project_asset(&service, &mut state, relative_path, false).unwrap();
    state.select_asset(&asset_id.to_string());

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.context_label, "Animation Clip3D");
    assert!(view.editable);
    assert_eq!(view.lanes.len(), 4);
    assert_eq!(view.lanes[0].group, "Bone 0");
    assert_eq!(view.lanes[0].name, "Translation");
    assert_eq!(view.lanes[0].value_kind, "Vec3Curve");
    assert_eq!(view.lanes[0].summary, "2 keys");
    assert_eq!(view.lanes[0].keys[1].time, 1.0);
    assert_eq!(view.lanes[0].keys[1].value, "[2, 0, 0]");
    assert_eq!(view.lanes[3].group, "Morph Targets");
    assert_eq!(view.lanes[3].name, "Smile");
    assert_eq!(view.lanes[3].keys[1].value, "1");
    assert!(view.status_label.contains("8 keys"));
}

#[test]
fn animation_clip3d_sample_rate_edit_rewrites_sample_rate() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-animation3d");
    service.reload_importers().unwrap();

    let relative_path =
        create_animation_clip_asset(&service, &mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&service, &state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    let operation = animation_clip3d_set_sample_rate(&service, &mut state, &asset_id, "60")
        .expect("edit clip hz");

    assert!(operation.has_effect());
    let text = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    assert!(text.contains("sample_rate = 60.0"));
    let view = selected_animation_view(&state).expect("animation view after edit");
    assert_eq!(view.sample_rate, 60.0);
}

#[test]
fn animation_clip3d_sample_rate_edit_rolls_back_when_reimport_fails() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/animations/broken.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation3d.animationclip3d\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 1.0\n\
         sample_rate = 24.0\n\
         loop_mode = \"Loop\"\n\n\
         [[tracks]]\n\
         bone_index = 0\n\n\
         [tracks.translations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0]\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = test_importer_catalog("acaciadata", "acaciadata", ImportStage::Aggregate)
        .register_imported_source(&mut registry, relative_path, ANIMATION_CLIP_3D_DATA_TYPE)
        .unwrap()
        .to_string();
    write_test_registry(&project_dir, &registry);
    state.set_assets(load_asset_registry(&service, &project_dir).unwrap());

    let err = animation_clip3d_set_sample_rate(&service, &mut state, &asset_id, "60").unwrap_err();

    let EditorProjectError::Import(failure) = err else {
        panic!("reimport failure must preserve the structured import failure");
    };
    assert_eq!(
        failure.phase(),
        acacia_import::ImportFailurePhase::Execution
    );
    assert_eq!(
        failure.kind(),
        acacia_import::ImportFailureKind::ImporterRejected
    );
    let canonical_source = source.canonicalize().unwrap();
    assert!(
        matches!(
            failure.context(),
            acacia_import::ImportFailureContext::Action { source_path, .. }
                if source_path == &canonical_source.to_string_lossy()
        ),
        "unexpected import failure context: {:?}",
        failure.context()
    );
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("sample_rate = 24.0"));
    assert!(!text.contains("sample_rate = 60.0"));
}

#[test]
fn animation_view_is_split_from_animation_authoring() {
    let animation_src = include_str!("../../project/animation.rs");
    let view_src = concat!(
        include_str!("../../project/animation/view.rs"),
        include_str!("../../project/animation/sprite_view.rs"),
    );

    assert!(
        animation_src.contains("#[path = \"animation/view.rs\"]\nmod view;"),
        "animation module must keep inspector and panel shaping in a focused submodule"
    );
    assert!(
        animation_src.contains("pub(super) use view::animation_clip_inspector_fields;")
            && animation_src.contains("pub(crate) use view::selected_animation_view;"),
        "animation module must re-export view entry points through the existing API"
    );
    for token in [
        "pub(in crate::project) fn animation_clip_inspector_fields(",
        "pub(crate) fn selected_animation_view(",
        "fn animation_clip3d_lanes(",
        "fn selected_sprite_animation_clip_view(",
        "fn selected_animation_node_view(",
    ] {
        assert!(
            view_src.contains(token),
            "animation view module must own `{token}`"
        );
        assert!(
            !animation_src.contains(token),
            "animation authoring module must not own view token `{token}`"
        );
    }
}
