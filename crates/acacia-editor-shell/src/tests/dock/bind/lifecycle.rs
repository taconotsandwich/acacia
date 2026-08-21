use super::*;

#[test]
fn bind_project_restores_viewport_as_authoring_surface() {
    let project = TempProject::new("viewport-authoring");
    let paths = project.paths();
    let mut saved_tree = registry::default_tree();
    assert!(saved_tree.select_panel(GAME_VIEW));
    assert!(saved_tree.is_selected(GAME_VIEW));
    persist::save(&paths, project.path(), &saved_tree, &[]).unwrap();

    let mut state = DockState::with_paths(paths);
    state.bind_project(project.path().to_path_buf());

    assert!(state.is_viewport_visible());
    assert!(!state.is_game_view_visible());
}

#[test]
fn panel_lifecycle_policy_is_split_from_dock_state_root() {
    let bind_src = include_str!("../../../dock/bind.rs");
    let panels_src = include_str!("../../../dock/bind/panels.rs");

    assert!(
        bind_src.contains("#[path = \"bind/panels.rs\"]\nmod panels;"),
        "dock state root must load panel lifecycle policy through a focused module"
    );
    for (prefix, name) in [
        ("pub fn ", "open_or_select_panel("),
        ("pub fn ", "toggle_panel("),
        ("pub fn ", "float_panel("),
        ("pub fn ", "dock_floating_panel("),
        ("pub fn ", "drop_panel("),
        ("fn ", "open_panel("),
        ("fn ", "pick_same_role_target("),
    ] {
        let helper = format!("{prefix}{name}");
        assert!(
            !bind_src.contains(&helper),
            "dock state root must not own panel lifecycle helper `{helper}`"
        );
        assert!(
            panels_src.contains(&helper),
            "panel lifecycle module must own helper `{helper}`"
        );
    }
}

#[test]
fn splitter_drag_policy_is_split_from_dock_state_root() {
    let bind_src = include_str!("../../../dock/bind.rs");
    let splitters_src = include_str!("../../../dock/bind/splitters.rs");

    assert!(
        bind_src.contains("#[path = \"bind/splitters.rs\"]\nmod splitters;"),
        "dock state root must load splitter drag policy through a focused module"
    );
    for (prefix, name) in [
        ("pub fn ", "drag_splitter("),
        ("fn ", "splitter_min_fractions("),
    ] {
        let helper = format!("{prefix}{name}");
        assert!(
            !bind_src.contains(&helper),
            "dock state root must not own splitter helper `{helper}`"
        );
        assert!(
            splitters_src.contains(&helper),
            "splitter module must own splitter helper `{helper}`"
        );
    }
}

#[test]
fn project_lifecycle_policy_is_split_from_dock_state_root() {
    let bind_src = include_str!("../../../dock/bind.rs");
    let project_src = include_str!("../../../dock/bind/project.rs");

    assert!(
        bind_src.contains("#[path = \"bind/project.rs\"]\nmod project;"),
        "dock state root must load project lifecycle policy through a focused module"
    );
    for (prefix, name) in [
        ("pub fn ", "bind_project("),
        ("pub fn ", "set_panel_availability("),
        ("pub fn ", "set_managed_panels("),
        ("pub fn ", "floating_panels("),
        ("pub fn ", "save("),
        ("pub fn ", "reset("),
    ] {
        let helper = format!("{prefix}{name}");
        assert!(
            !bind_src.contains(&helper),
            "dock state root must not own project lifecycle helper `{helper}`"
        );
        assert!(
            project_src.contains(&helper),
            "project lifecycle module must own helper `{helper}`"
        );
    }
}

#[test]
fn managed_panels_are_window_menu_entries_and_dock_like_registered_panels() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    state.set_managed_panels(vec![ManagedPanelDescriptor {
        id: "acacia.tests.plugin.window".to_string(),
        title: "Plugin Window".to_string(),
        closable: true,
        role: PanelRole::Inspector,
        default_region: Region::Right,
        default_floating: false,
    }]);

    let menu = state.window_menu_entries();
    let entry = menu
        .iter()
        .find(|entry| entry.id.as_str() == "acacia.tests.plugin.window")
        .expect("managed panel should appear in Window menu");
    assert_eq!(entry.title.as_str(), "Plugin Window");
    assert!(!entry.open);

    state.toggle_panel("acacia.tests.plugin.window");
    state.resolve();

    assert!(state.is_panel_mounted("acacia.tests.plugin.window"));
    let leaf = state
        .layout
        .leaves
        .iter()
        .find(|leaf| {
            leaf.tabs
                .iter()
                .any(|tab| tab == "acacia.tests.plugin.window")
        })
        .expect("managed panel should dock into a leaf");
    let slot = state.leaf_slot(leaf);
    let tab = (0..slot.tabs.row_count())
        .filter_map(|index| slot.tabs.row_data(index))
        .find(|tab| tab.panel_id.as_str() == "acacia.tests.plugin.window")
        .expect("managed panel tab should be present");
    assert_eq!(tab.title.as_str(), "Plugin Window");
    assert_eq!(tab.short_title.as_str(), "Plugin Window");
}

#[test]
fn disabled_package_panels_are_not_menu_entries_or_openable() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-rendering"]).unwrap();
    let mut state = DockState::new();
    state.set_panel_availability(PanelAvailability::for_packages(&packages));
    state.set_area(1280.0, 720.0);
    state.resolve();

    let menu_ids = state
        .window_menu_entries()
        .into_iter()
        .map(|entry| entry.id.to_string())
        .collect::<Vec<_>>();
    assert!(menu_ids.contains(&VIEWPORT.to_string()));
    assert!(!menu_ids.contains(&TIMELINE.to_string()));

    state.toggle_panel(TIMELINE);
    state.open_or_select_panel(TIMELINE);
    state.float_panel(TIMELINE);

    assert!(!state.is_panel_mounted(TIMELINE));
}

#[test]
fn managed_panels_can_default_to_floating_without_being_remapped() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });
    state.set_managed_panels(vec![ManagedPanelDescriptor {
        id: "acacia.tests.floating.window".to_string(),
        title: "Floating Plugin".to_string(),
        closable: true,
        role: PanelRole::Render,
        default_region: Region::Center,
        default_floating: true,
    }]);

    state.toggle_panel("acacia.tests.floating.window");

    assert!(state.is_floating("acacia.tests.floating.window"));
    assert!(state.is_panel_mounted("acacia.tests.floating.window"));
}
