use super::*;

/// The inspector's `on_edit_asset_field` handler routes an asset-target edit
/// to `EditorService::set_asset_field` with the row's raw `field_key` and the
/// committed value. This exercises that exact call against a real material
/// project the way the wired handler does: it must rewrite the source file,
/// succeed, and return the World/Assets/Inspector/Console/History refresh
/// hints the apply path relies on.
#[test]
fn edit_asset_field_dispatch_rewrites_material_and_refreshes_surfaces() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_dir = temp.path().join("dispatch-project");
    let (mut service, _info) =
        EditorService::create_project(&project_dir, None).expect("create project");
    let (create_result, material_id) = service.create_material("Metal", [1.0, 1.0, 1.0, 1.0]);
    assert!(create_result.is_success(), "material create should succeed");
    let asset_id = material_id.expect("created material id");

    // The shell sets the asset as the inspector target before any field edit;
    // mirror that so the dispatch context matches the live handler.
    let select = service.select_asset(&asset_id);
    assert!(select.is_success(), "asset selection should succeed");

    // This is the precise call `on_edit_asset_field` makes: the raw TOML key
    // (`base_color`, no "Material" prefix) and the committed value.
    let result = service.set_asset_field(&asset_id, "base_color", "1, 0, 0, 1");
    assert!(
        result.is_success(),
        "asset-field dispatch should succeed: {}",
        result.message
    );
    assert!(
        result.refresh_hints.contains(&EditorRefreshHint::World)
            && result.refresh_hints.contains(&EditorRefreshHint::Assets)
            && result.refresh_hints.contains(&EditorRefreshHint::Inspector)
            && result.refresh_hints.contains(&EditorRefreshHint::Console)
            && result.refresh_hints.contains(&EditorRefreshHint::History),
        "asset-field dispatch should request every surface the apply path refreshes: {:?}",
        result.refresh_hints
    );

    // The edited key reaches the on-disk material source verbatim.
    let source_rel = service
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .map(|asset| asset.path)
        .expect("material asset in snapshot");
    let source =
        std::fs::read_to_string(project_dir.join(source_rel)).expect("read material source file");
    assert!(
        source.contains("base_color = [1.0, 0.0, 0.0, 1.0]"),
        "edited base_color should be written to the material source: {source}"
    );

    // An unknown key is rejected to the console without panicking, matching the
    // handler's reliance on the service to validate rather than the shell.
    let rejected = service.set_asset_field(&asset_id, "not_a_material_field", "1");
    assert!(
        !rejected.is_success(),
        "unknown asset field should be rejected, not applied"
    );
}

/// The Window-menu `on_select_project_settings` handler and the inspector's
/// `on_edit_project_setting` handler dispatch to
/// `EditorService::select_project_settings` / `set_project_setting`, with the
/// shell's real injected provider categories. This walks that exact path:
/// the shell injects `project_settings_categories`, selects the
/// project-settings target (so the inspector renders one section per
/// category), then commits a physics-gravity edit through the qualified
/// field-key the inspector row carries verbatim. The edit must succeed,
/// refresh the inspector, and reach the on-disk physics settings file — the
/// flow the user drives by hand (open Project Settings, edit gravity, check
/// `settings/project/physics.acaciadata`).
#[test]
fn project_settings_dispatch_selects_and_rewrites_physics_gravity() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_dir = temp.path().join("settings-project");
    let (service, _info) =
        EditorService::create_project(&project_dir, None).expect("create project");
    // Exactly what `build_host` injects: the production provider categories.
    let mut service = service.with_settings_categories(project_settings_categories());

    // `on_select_project_settings` switches the inspector to the settings
    // target; the sections it renders are the injected categories, so Physics
    // (a shell-linked provider) must be present.
    let select = service.select_project_settings();
    assert!(
        select.is_success(),
        "select project settings should succeed"
    );
    let snapshot = service.snapshot();
    assert_eq!(snapshot.inspector_target_type, "project-settings");
    assert!(
        snapshot
            .inspector_sections
            .iter()
            .any(|section| section.title == "Physics"),
        "the injected Physics category should render a settings section: {:?}",
        snapshot
            .inspector_sections
            .iter()
            .map(|section| section.title.clone())
            .collect::<Vec<_>>()
    );
    // Input is a newly-linked provider whose schema has fields, so its
    // category must also render a section (Navigation's schema is empty, so
    // it intentionally renders none and is not asserted here).
    assert!(
        snapshot
            .inspector_sections
            .iter()
            .any(|section| section.title == "Input"),
        "the injected Input category should render a settings section: {:?}",
        snapshot
            .inspector_sections
            .iter()
            .map(|section| section.title.clone())
            .collect::<Vec<_>>()
    );

    // The precise call `on_edit_project_setting` makes: the category-qualified
    // field key the inspector row carries (`physics/gravity`) and the committed
    // value. Gravity is a Vec3 row, committed as a comma-separated triple.
    let result = service.set_project_setting("physics/gravity", "0, -20, 0");
    assert!(
        result.is_success(),
        "project-setting dispatch should succeed: {}",
        result.message
    );
    assert!(
        result.refresh_hints.contains(&EditorRefreshHint::Inspector)
            && result.refresh_hints.contains(&EditorRefreshHint::Console)
            && result.refresh_hints.contains(&EditorRefreshHint::History),
        "project-setting dispatch should request the surfaces the apply path refreshes: {:?}",
        result.refresh_hints
    );

    // The edit lands in the provider's settings file, creating it if the fresh
    // project did not scaffold one.
    let settings_path = project_dir
        .join("settings/project")
        .join("physics.acaciadata");
    let source = std::fs::read_to_string(&settings_path)
        .expect("physics settings file should exist after the edit");
    assert!(
        source.contains("gravity"),
        "edited gravity should be written to the physics settings file: {source}"
    );

    // An unknown qualified key is rejected without mutating, matching the
    // handler's reliance on the service to validate.
    let rejected = service.set_project_setting("physics/not_a_field", "1");
    assert!(
        !rejected.is_success(),
        "unknown project-setting field should be rejected, not applied"
    );
}

/// `note_settings_apply_on_next_play` is the "applies on next play" surface:
/// it must drop a console hint after a *successful* settings edit while a play
/// session is active, and stay silent otherwise (not playing, or a failed /
/// no-op edit). Mirrors what the `on_edit_project_setting` wire does after the
/// service write.
#[test]
fn settings_edit_while_playing_hints_applies_on_next_play() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_dir = temp.path().join("hint-project");
    let (service, _info) =
        EditorService::create_project(&project_dir, None).expect("create project");
    let mut service = service.with_settings_categories(project_settings_categories());

    let hint = "Settings change applies on next play.";
    let console_has_hint = |service: &EditorService| {
        service
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == hint)
    };

    // Not playing: a successful edit drops no hint.
    let edit = service.set_project_setting("physics/gravity", "0, -20, 0");
    note_settings_apply_on_next_play(&mut service, &edit, false);
    assert!(
        !console_has_hint(&service),
        "no hint should appear when nothing is playing"
    );

    // Playing + successful edit: the hint is surfaced.
    let edit = service.set_project_setting("physics/gravity", "0, -15, 0");
    assert!(edit.is_success());
    note_settings_apply_on_next_play(&mut service, &edit, true);
    assert!(
        console_has_hint(&service),
        "a successful edit while playing should hint that it applies next play"
    );

    // Playing but the edit failed: no hint (the change never landed).
    let failed = EditorCommandResult::failed(
        "bad",
        "settings",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Console],
    );
    let before = service.snapshot().console_entries.len();
    note_settings_apply_on_next_play(&mut service, &failed, true);
    assert_eq!(
        service.snapshot().console_entries.len(),
        before,
        "a failed edit must not emit the apply-on-next-play hint"
    );
}
