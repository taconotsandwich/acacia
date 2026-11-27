use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::*;
use crate::config::LauncherConfig;
use crate::store::LauncherStore;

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
        assert!(state.preview_project_path(name).contains("lowercase letters"));
    }
}

fn test_package(supported: bool, requested: bool, enabled: bool, editable: bool) -> ProjectPackageInfo {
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
    assert!(
        rows.iter()
            .all(|row| !(row.is_header && row.name.as_str().contains("Platform")))
    );
}

/// The package each host preselects: the platform it can build for itself.
fn host_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "acacia-platform-macos"
    } else if cfg!(windows) {
        "acacia-platform-windows"
    } else {
        "acacia-platform-linux"
    }
}

#[test]
fn start_create_adds_the_host_platform_to_the_default_template() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.start_create().unwrap();
    let template = packages_for_template(&state.wizard.template_id).unwrap();
    assert!(!template.iter().any(|package| package == host_platform()));
    assert_eq!(
        state.wizard.packages,
        template
            .into_iter()
            .chain([host_platform().to_owned()])
            .collect::<BTreeSet<_>>()
    );
    // The template stays chosen, and the platform shows as the user's pick.
    assert_eq!(state.wizard.template_id, default_template_id().unwrap());
    let row = state
        .wizard
        .rows()
        .into_iter()
        .find(|row| row.id == host_platform())
        .unwrap();
    assert!(row.requested);
    assert_eq!(row.domain, "Platform");
}

#[test]
fn the_preselected_platform_reaches_the_created_project() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.start_create().unwrap();
    state.set_git_init(false);
    let project = state.create("platformed").unwrap();
    assert!(
        project
            .requested_engine_packages
            .iter()
            .any(|package| package == host_platform()),
        "{:?}",
        project.requested_engine_packages
    );
    assert!(!project.platform_targets.is_empty());
    assert!(!project.path.join(".git").exists());
}

/// A template applied as it ships is copied as it ships, its own manifest
/// settings and a git repository with it.
#[test]
fn an_applied_template_is_created_as_it_ships() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = test_state(temp.path().join("projects"));
    state.start_create().unwrap();
    state.apply_template("sample-nostd-minimal").unwrap();
    assert!(!state.wizard.packages.contains(host_platform()));
    let project = state.create("handheld").unwrap();
    let manifest = std::fs::read_to_string(project.path.join("acacia.toml")).unwrap();
    assert!(manifest.contains("[build.host.handheld]"), "{manifest}");
    assert!(project.path.join(".git").exists());
}
