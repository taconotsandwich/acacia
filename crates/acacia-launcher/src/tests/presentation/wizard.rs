use super::*;

fn test_state(project_root: PathBuf) -> LauncherController {
    let user_root = project_root
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("launcher-user-data");
    LauncherController::new(
        LauncherStore::at(user_root),
        LauncherConfig {
            project_root,
            ..Default::default()
        },
        None,
    )
}

#[test]
fn preview_project_path_shows_the_slug_create_project_will_actually_use() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("projects");
    let state = test_state(root.clone());

    let preview = state.preview_project_path("dogfood-quest");

    assert!(preview.contains("dogfood-quest"));
    assert!(preview.contains(&root.join("dogfood-quest").display().to_string()));
}

#[test]
fn preview_project_path_explains_invalid_project_names() {
    let temp = tempfile::tempdir().unwrap();
    let state = test_state(temp.path().join("projects"));

    for name in ["!!!", "My Game", "my_game", "game--name"] {
        assert!(state
            .preview_project_path(name)
            .contains("lowercase letters"));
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
    state.wizard.package_options = vec![
        test_package_named("acacia-rendering2d", "Feature"),
        test_package_named("acacia-platform-linux", "Platform"),
        test_package_named("acacia-core", "Core"),
    ];

    let rows = state.wizard.rows();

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
fn filtered_package_choice_targets_catalog_identity() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.start_create().unwrap();
    state.filter_packages("rendering2d");
    let row = state
        .wizard()
        .rows()
        .into_iter()
        .find(|row| row.id == "acacia-rendering2d")
        .unwrap();
    assert!(state.toggle_package(&row.id, true));
    assert!(state.wizard.packages.contains("acacia-rendering2d"));
    assert!(state.wizard.template_id.is_empty());
    assert!(!state.toggle_package("absent-package", true));
}

#[test]
fn build_create_package_rows_filters_case_insensitively_and_drops_empty_groups() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.wizard.package_options = vec![
        test_package_named("acacia-rendering2d", "Feature"),
        test_package_named("acacia-platform-linux", "Platform"),
    ];
    state.wizard.filter = "RENDER".to_string();

    let rows = state.wizard.rows();

    let packages = rows.iter().filter(|row| !row.is_header).collect::<Vec<_>>();
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].id.as_str(), "acacia-rendering2d");
    assert!(rows
        .iter()
        .all(|row| !(row.is_header && row.name.as_str().contains("Platform"))));
}
