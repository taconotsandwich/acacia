#[test]
fn project_lifecycle_is_split_from_project_facade() {
    let project_src = include_str!("../../project.rs");
    let lifecycle_src = include_str!("../../project/lifecycle.rs");

    assert!(
        project_src.contains("#[path = \"project/lifecycle.rs\"]\nmod lifecycle;"),
        "project facade must declare the focused lifecycle module"
    );
    for token in [
        "open_project_into_state",
        "create_project_into_state",
        "save_project_world_from_state",
        "load_project_world_file",
    ] {
        assert!(
            lifecycle_src.contains(&format!("pub fn {token}(")),
            "project lifecycle module must own `{token}`"
        );
        assert!(
            !project_src.contains(&format!("pub fn {token}(")),
            "project facade must not own lifecycle function `{token}`"
        );
    }
    assert!(
        lifecycle_src.contains("pub struct LoadedProjectInfo"),
        "project lifecycle module must own LoadedProjectInfo"
    );
    assert!(
        !project_src.contains("pub struct LoadedProjectInfo"),
        "project facade must not own LoadedProjectInfo"
    );
}

#[test]
fn project_asset_import_uses_core_results_and_stays_split_from_facade() {
    let project_src = include_str!("../../project.rs");
    let asset_import_src = include_str!("../../project/asset_import.rs");
    let asset_create_src = include_str!("../../project/asset_create.rs");
    let asset_lifecycle_src = include_str!("../../project/asset_lifecycle.rs");

    assert!(
        project_src.contains("#[path = \"project/asset_import.rs\"]\nmod asset_import;"),
        "project facade must keep high-level import/reimport orchestration in asset_import"
    );
    assert!(
        project_src.contains(
            "pub use asset_import::{\n    ProjectImportOptions, apply_background_import_outcome, import_project_asset,\n    import_project_asset_with_options,"
        ),
        "project facade must re-export asset import API without owning its implementation"
    );
    for token in [
        "pub struct ProjectImportOptions",
        "pub fn import_project_asset(",
        "pub fn import_project_asset_with_options(",
        "pub fn reimport_project_asset(",
        "pub fn reimport_stale_project_assets(",
        "pub fn apply_background_import_outcome(",
    ] {
        assert!(
            asset_import_src.contains(token),
            "asset_import module must own `{token}`"
        );
        assert!(
            !project_src.contains(token),
            "project facade must not own asset import token `{token}`"
        );
    }
    type ApplyBackgroundImport = fn(
        &acacia_import::ProjectImportService,
        &mut crate::state::EditorState,
        &[acacia_import::ImportOutcome],
        &acacia_asset::Sha256Digest,
        Option<&acacia_asset::Sha256Digest>,
    ) -> Result<(), EditorProjectError>;
    let _: ApplyBackgroundImport = apply_background_import_outcome;
    assert!(
        asset_lifecycle_src.contains("use super::asset_import::ProjectImportOptions;"),
        "asset lifecycle must depend on the import module only for editor options"
    );
    assert!(
        asset_lifecycle_src.contains(") -> Result<ImportOutcome, ImportFailure>"),
        "asset lifecycle must return the canonical structured import failure directly"
    );
    assert!(
        asset_create_src.contains("pub fn create_primitive_mesh_asset("),
        "asset creation module must own primitive mesh creation"
    );
    assert!(
        !project_src.contains("pub fn create_primitive_mesh_asset("),
        "project facade must not own primitive mesh creation"
    );
}

#[test]
fn project_script_asset_creation_is_split_into_scripts_module() {
    let project_src = include_str!("../../project.rs");
    let scripts_src = include_str!("../../project/scripts/authoring.rs");

    // The facade re-exports the scripts module through several statements, so the
    // pin reads each one rather than a single expected spelling of one of them.
    let reexports_script_creation = project_src
        .match_indices("pub use scripts::")
        .filter_map(|(start, keyword)| project_src[start + keyword.len()..].split(';').next())
        .any(|statement| statement.contains("create_project_script_asset"));
    assert!(
        reexports_script_creation,
        "project facade must re-export script creation through the scripts module"
    );
    assert!(
        scripts_src.contains("pub fn create_project_script_asset("),
        "scripts module must own script asset creation"
    );
    assert!(
        !project_src.contains("pub fn create_project_script_asset("),
        "project facade must not own script asset creation"
    );
    for token in [
        "normalize_script_class_name",
        "project_script_namespace",
        "script_template",
    ] {
        assert!(
            scripts_src.contains(token),
            "scripts module must use script path helper `{token}`"
        );
    }
}

#[test]
fn project_engine_data_type_classifiers_are_split_from_facade() {
    let project_src = include_str!("../../project.rs");
    let data_types_src = include_str!("../../project/data_types.rs");

    assert!(
        project_src.contains("#[path = \"project/data_types.rs\"]\nmod data_types;"),
        "project facade must keep engine data type classifiers in a focused module"
    );
    for token in [
        "pub(super) const TIMELINE_DATA_TYPE",
        "pub(super) const SPRITE_ANIMATION_CLIP_DATA_TYPE",
        "pub(super) const ANIMATION_CLIP_3D_DATA_TYPE",
        "pub(super) fn is_timeline_type(",
        "pub(super) fn is_animation_clip_data_type(",
    ] {
        assert!(
            data_types_src.contains(token),
            "data_types module must own `{token}`"
        );
    }
    for token in [
        "const TIMELINE_DATA_TYPE",
        "const SPRITE_ANIMATION_CLIP_DATA_TYPE",
        "const ANIMATION_CLIP_3D_DATA_TYPE",
        "fn is_timeline_type(",
        "fn is_animation_clip_data_type(",
    ] {
        assert!(
            !project_src.contains(token),
            "project facade must not own data type token `{token}`"
        );
    }
}
