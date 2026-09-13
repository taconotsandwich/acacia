use super::view::*;

use super::*;

fn test_state(project_root: PathBuf) -> LauncherUiState {
    let user_root = project_root
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("launcher-user-data");
    LauncherUiState {
        store: LauncherStore::at(user_root),
        config: LauncherConfig {
            project_root,
            ..LauncherConfig::default()
        },
        editor_manifest: None,
        projects: Vec::new(),
        create_packages: BTreeSet::new(),
        create_package_options: Vec::new(),
        create_filter: String::new(),
    }
}

#[test]
fn preview_project_path_shows_the_slug_create_project_will_actually_use() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("projects");
    let state = test_state(root.clone());

    let preview = preview_project_path(&state, "dogfood-quest");

    assert!(preview.contains("dogfood-quest"));
    assert!(preview.contains(&root.join("dogfood-quest").display().to_string()));
}

#[test]
fn preview_project_path_explains_invalid_project_names() {
    let temp = tempfile::tempdir().unwrap();
    let state = test_state(temp.path().join("projects"));

    for name in ["!!!", "My Game", "my_game", "game--name"] {
        assert!(preview_project_path(&state, name).contains("lowercase letters"));
    }
}

#[test]
fn delete_rule_offers_remove_from_list_for_a_missing_internal_project() {
    // The bug this fixes: a project whose folder was deleted while sitting
    // inside the project root used to get NEITHER action -- Delete needs
    // the folder, and Remove-from-List was external-only -- so it was
    // permanently stuck in the list.
    assert!(removable_from_list(false, true));
    assert!(!movable_to_trash(true));
}

#[test]
fn delete_rule_offers_remove_from_list_for_a_missing_external_project() {
    assert!(removable_from_list(true, true));
    assert!(!movable_to_trash(true));
}

#[test]
fn delete_rule_offers_only_trash_for_an_existing_internal_project() {
    assert!(!removable_from_list(false, false));
    assert!(movable_to_trash(false));
}

#[test]
fn delete_rule_offers_both_for_an_existing_external_project() {
    assert!(removable_from_list(true, false));
    assert!(movable_to_trash(false));
}

#[test]
fn delete_prompt_matches_the_offered_actions() {
    assert_eq!(
        delete_prompt(true, true),
        "Confirm removing project from the list or moving it to Trash"
    );
    assert_eq!(
        delete_prompt(true, false),
        "Confirm removing project from the list"
    );
    assert_eq!(
        delete_prompt(false, true),
        "Confirm moving project to Trash"
    );
}

/// The delete banner's two action buttons must be gated on the derived
/// remove/trash booleans (so a missing-folder project inside the project
/// root can still be removed from the list), not on the old external-only
/// property that left such rows with no available action.
#[test]
fn delete_banner_gates_actions_on_remove_and_trash_booleans() {
    let ui_src = include_str!("../../../ui/workspace.slint");
    assert!(
        !ui_src.contains("pending-delete-external"),
        "workspace.slint: the external-only delete gating must be replaced by the \
         remove/trash booleans"
    );
    assert!(
        ui_src.contains("if root.pending-delete-can-remove:"),
        "workspace.slint: Remove from List must be gated on pending-delete-can-remove"
    );
    assert!(
        ui_src.contains("if root.pending-delete-can-trash:"),
        "workspace.slint: Move to Trash must be gated on pending-delete-can-trash"
    );
}

fn test_package(
    supported: bool,
    requested: bool,
    enabled: bool,
    editable: bool,
) -> ProjectPackageInfo {
    ProjectPackageInfo {
        id: "acacia-test".to_string(),
        display_name: "Test".to_string(),
        description: "Test package".to_string(),
        domain: "Feature".to_string(),
        supported,
        requested,
        enabled,
        editable,
    }
}

#[test]
fn package_action_hides_the_button_for_an_unrequested_dependency() {
    // Pulled in only because another selected package needs it: already
    // active, so "Add" would be a confusing no-op affordance.
    let dependency = test_package(true, false, true, true);
    assert_eq!(package_action(&dependency), "");
}

#[test]
fn package_action_offers_add_for_a_truly_unselected_package() {
    let available = test_package(true, false, false, true);
    assert_eq!(package_action(&available), "Add");
}

#[test]
fn package_action_offers_remove_for_a_selected_package() {
    let selected = test_package(true, true, true, true);
    assert_eq!(package_action(&selected), "Remove");
}

#[test]
fn package_action_labels_a_non_editable_enabled_package_as_included() {
    // e.g. Acacia Core: kind = required, always enabled, never editable.
    let required = test_package(true, false, true, false);
    assert_eq!(package_action(&required), "Included");
}

#[test]
fn package_action_is_blank_for_an_unsupported_package() {
    let unsupported = test_package(false, false, false, false);
    assert_eq!(package_action(&unsupported), "");
}

fn test_package_named(id: &str, domain: &str) -> ProjectPackageInfo {
    ProjectPackageInfo {
        id: id.to_string(),
        display_name: format!("{id} display"),
        description: format!("{id} description"),
        domain: domain.to_string(),
        supported: true,
        requested: false,
        enabled: false,
        editable: true,
    }
}

#[test]
fn build_create_package_rows_groups_platform_before_feature() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.create_package_options = vec![
        test_package_named("acacia-rendering2d", "Feature"),
        test_package_named("acacia-platform-linux", "Platform"),
        test_package_named("acacia-core", "Core"),
    ];

    let rows = build_create_package_rows(&state);

    let headers = rows
        .iter()
        .filter(|row| row.is_header)
        .map(|row| row.name.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        headers,
        vec![
            "Core".to_string(),
            "Platform target (required for File > Build)".to_string(),
            "Feature".to_string(),
        ]
    );
    let platform_header = rows
        .iter()
        .position(|row| row.is_header && row.name.as_str().contains("Platform"))
        .unwrap();
    let platform_package = rows
        .iter()
        .position(|row| row.id.as_str() == "acacia-platform-linux")
        .unwrap();
    let feature_header = rows
        .iter()
        .position(|row| row.is_header && row.name.as_str() == "Feature")
        .unwrap();
    assert!(platform_header < platform_package);
    assert!(platform_package < feature_header);
}

#[test]
fn build_create_package_rows_option_index_targets_the_underlying_package() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.create_package_options = vec![
        test_package_named("acacia-rendering2d", "Feature"),
        test_package_named("acacia-rendering3d", "Feature"),
    ];

    let rows = build_create_package_rows(&state);
    let render3d_row = rows
        .iter()
        .find(|row| row.id.as_str() == "acacia-rendering3d")
        .unwrap();

    // Grouping/filtering reorders the display list, so toggling a row
    // must key off its stable option-index rather than its position here.
    assert_eq!(
        state.create_package_options[render3d_row.option_index as usize].id,
        "acacia-rendering3d"
    );
}

#[test]
fn build_create_package_rows_filters_case_insensitively_and_drops_empty_groups() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.create_package_options = vec![
        test_package_named("acacia-rendering2d", "Feature"),
        test_package_named("acacia-platform-linux", "Platform"),
    ];
    state.create_filter = "RENDER".to_string();

    let rows = build_create_package_rows(&state);

    let packages = rows.iter().filter(|row| !row.is_header).collect::<Vec<_>>();
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].id.as_str(), "acacia-rendering2d");
    assert!(rows
        .iter()
        .all(|row| !(row.is_header && row.name.as_str().contains("Platform"))));
}

/// INVARIANT (dogfood finding X3, corrected): the originally shipped fix
/// (a per-row `scroll-event` handler on `ProjectCard`'s `TouchArea` plus a
/// `WheelScrollArea` wrapper inside `PackageCard`) could never fire.
/// Slint 1.16's `ListView` is built on `Flickable`, and
/// `Flickable::handle_mouse_filter`'s `MouseEvent::Wheel` arm intercepts a
/// `TouchPhase::Started` event unconditionally (confirmed in the vendored
/// `i-slint-core` `items/flickable.rs`) -- Flickable, an ancestor of every
/// row, swallows the event before any row's `TouchArea` ever sees it,
/// discrete notch or not. The real fix (`wheel_scroll`) is a
/// window-level winit hook that normalizes a `Started` notch into a
/// synthetic `PointerScrolled` dispatch, which needs none of the per-row
/// plumbing.
#[test]
fn launcher_lists_have_no_inert_per_row_wheel_scaffolding() {
    let ui_src = include_str!("../../../ui/main.slint");

    assert!(
        !ui_src.contains("WheelScrollArea"),
        "main.slint: the inert X3 WheelScrollArea workaround must be fully removed"
    );
    assert!(
        !ui_src.contains("list-viewport-y") && !ui_src.contains("target-viewport-y"),
        "main.slint: the inert X3 forwarded-viewport plumbing must be fully removed"
    );
    assert!(
        !ui_src.contains("scroll-event(event) => {"),
        "main.slint: the inert X3 row scroll-event handler must be fully removed"
    );
}

/// INVARIANT (dogfood finding X3, corrected): the window-level winit hook
/// (`wheel_scroll::install_wheel_scroll_hook`) must be installed on the
/// launcher's single window.
#[test]
fn wheel_scroll_hook_is_installed_on_the_launcher_window() {
    let main_src = include_str!("../../main.rs");
    assert!(
        main_src.contains("install_wheel_scroll_hook(window.window());"),
        "the launcher window must install the wheel-scroll hook at startup"
    );
}
