use super::*;
use acacia_ui_api::UICollectionFieldId;
use acacia_window::{WindowMenu, WindowMenuEntry, WindowMenuItem, WindowMenus, WindowShortcut};

pub(super) fn item(app: &App, id: &str) -> Option<WindowMenuItem> {
    app.world
        .resource::<WindowMenus>()
        .get(PRIMARY_WINDOW_ID)
        .iter()
        .find_map(|menu| menu.item(id))
        .cloned()
}

fn menu(app: &App, id: &str) -> Option<WindowMenu> {
    fn find<'a>(menus: &'a [WindowMenu], id: &str) -> Option<&'a WindowMenu> {
        menus.iter().find_map(|menu| {
            (menu.id == id).then_some(menu).or_else(|| {
                menu.entries.iter().find_map(|entry| match entry {
                    WindowMenuEntry::Menu(child) => find(std::slice::from_ref(child), id),
                    _ => None,
                })
            })
        })
    }
    find(app.world.resource::<WindowMenus>().get(PRIMARY_WINDOW_ID), id).cloned()
}

fn labels(menu: &WindowMenu) -> Vec<String> {
    menu.entries
        .iter()
        .map(|entry| match entry {
            WindowMenuEntry::Menu(menu) => format!("{} >", menu.label),
            WindowMenuEntry::Item(item) => item.label.clone(),
            WindowMenuEntry::System(_) => "system".into(),
            WindowMenuEntry::Separator => "-".into(),
        })
        .collect()
}

/// The text a row of `group` shows in `field`.
pub(super) fn row_text(app: &App, entity: acacia_core::Entity, group: &str, key: &str, field: &str) -> String {
    let rows = super::activity::rows(app, entity, group);
    let row = rows
        .iter()
        .find(|row| row.key == acacia_ui_mount::UISelectionKey::Text(key.into()))
        .unwrap_or_else(|| panic!("{group} has no row {key}"));
    match row.field(UICollectionFieldId::from_name(field)) {
        Some(value) if value.as_text().is_some() => value.as_text().unwrap().to_owned(),
        other => panic!("{group} row {key} field {field}: {other:?}"),
    }
}

/// Slint's File and Edit items: Open Project… is Primary+Shift+O, Rename is a
/// bare F2, Project Settings… is Primary+, and always enabled, and New World,
/// Open World… and Build Scripts need no project (`main.slint` 74-273).
#[test]
fn file_and_edit_items_declare_the_slint_shortcuts_and_rules() {
    let primary = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let open_project = item(&app, "open-project").unwrap();
    assert_eq!(
        open_project.shortcut,
        Some(WindowShortcut::new("Keyboard/KeyO", true, true))
    );
    assert_eq!(
        row_text(&app, entity, "menu-file", "open-project", "shortcut"),
        format!("{primary}+Shift+O")
    );
    let rename = item(&app, "rename").unwrap();
    assert_eq!(rename.shortcut, Some(WindowShortcut::new("Keyboard/F2", false, false)));
    assert_eq!(row_text(&app, entity, "menu-edit", "rename", "shortcut"), "F2");
    let settings = item(&app, "project-settings").unwrap();
    assert!(settings.enabled, "Project Settings… has no enable rule");
    assert_eq!(
        row_text(&app, entity, "menu-edit", "project-settings", "shortcut"),
        format!("{primary}+,")
    );
    for id in ["new-world", "open-world", "build-scripts"] {
        assert!(item(&app, id).unwrap().enabled, "{id} is enabled");
    }
    for id in ["save", "save-as", "close-world"] {
        assert!(!item(&app, id).unwrap().enabled, "{id} needs a world");
    }
    // Pause keeps its shortcut while it cannot pause; Step has none.
    let pause = item(&app, "pause").unwrap();
    assert!(!pause.enabled);
    assert_eq!(pause.checked, Some(false));
    assert_eq!(
        row_text(&app, entity, "menu-play", "pause", "shortcut"),
        format!("{primary}+Shift+P")
    );
    let step = item(&app, "step").unwrap();
    assert!(!step.enabled);
    assert_eq!(step.shortcut, None);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's `commands.rename` follows the inspector: its target must be a
/// world node and it must show one node (`commands.rs`
/// `EditCommandState::commands`).
#[test]
fn rename_follows_the_inspector_target_and_its_selection_count() {
    let (mut app, thread, _entity) = fixture();
    let (first, second) = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let first = session.snapshot().selected_node_id;
            assert!(session.create_node().is_success());
            (first, session.snapshot().selected_node_id)
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(item(&app, "rename").unwrap().enabled);
    thread
        .handle()
        .with_session(move |session| {
            assert!(session.select_node(&first).is_success());
            assert!(session.set_inspector_locked(true).is_success());
            assert!(session.select_nodes(&[first, second]).is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(
        item(&app, "rename").unwrap().enabled,
        "a locked inspector shows one node"
    );
    thread
        .handle()
        .with_session(|session| {
            assert!(session.set_inspector_locked(false).is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(!item(&app, "rename").unwrap().enabled, "two nodes shown");
    thread
        .handle()
        .with_session(|session| {
            assert!(session.select_project_settings().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(!item(&app, "rename").unwrap().enabled, "no node shown");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Copy and Paste exist only in the graph edit context
/// (`if EditorBridge.graph-edit-context-active`).
#[test]
fn copy_and_paste_are_absent_outside_the_graph_edit_context() {
    let (mut app, thread, _entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(item(&app, "copy").is_none());
    assert!(item(&app, "paste").is_none());
    assert_eq!(
        labels(&menu(&app, "menu-edit").unwrap())[2..],
        ["-", "Duplicate", "Delete", "Rename", "-", "Project Settings…"]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint always declares the Managed menu, so its title shows and its popup
/// opens empty; Node > Create drops the separator it would end on.
#[test]
fn managed_menu_shows_without_commands_and_create_ends_on_its_header() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let managed = menu(&app, "menu-managed").expect("Managed is always declared");
    assert!(managed.entries.is_empty());
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let title = document.element_handle(&app.world, "menu-managed-open").unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, title).unwrap();
        assert!(rect.width.get() > 0.0, "the Managed title shows");
    }
    menus::open(&mut app, entity, "menu-managed");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let popup = document
            .resolve(&app.world, document.element_handle(&app.world, "menu-managed").unwrap())
            .unwrap();
        assert!(
            acacia_ui_mount::UIWorldViews::new(&app.world)
                .tree(document)
                .is_open_popup(popup)
        );
    }
    assert_eq!(
        labels(&menu(&app, "menu-node-create").unwrap()),
        ["Top level (no selection)"]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The window's own bar shows a menu only through a title and a popup its
/// document holds, so the document has both for every menu of the bar and a
/// popup for every submenu.
#[test]
fn every_menu_of_the_bar_has_its_title_and_popup() {
    fn submenus(menu: &WindowMenu) -> Vec<String> {
        let children = menu.entries.iter().filter_map(|entry| match entry {
            WindowMenuEntry::Menu(child) => Some(child),
            _ => None,
        });
        children
            .flat_map(|child| std::iter::once(child.id.clone()).chain(submenus(child)))
            .collect()
    }
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let menus = app.world.resource::<WindowMenus>().get(PRIMARY_WINDOW_ID).to_vec();
    assert!(!menus.is_empty(), "the bar has menus");
    let (mut missing, mut titles) = (Vec::new(), Vec::new());
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        for menu in &menus {
            let title = format!("{}-open", menu.id);
            match document.element_handle(&app.world, &title) {
                Some(element) => {
                    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
                    assert!(rect.width.get() > 0.0, "{} shows its title", menu.label);
                    titles.push((rect.x, menu.label.clone()));
                }
                None => missing.push(title),
            }
            missing.extend(
                std::iter::once(menu.id.clone())
                    .chain(submenus(menu))
                    .filter(|popup| document.element_handle(&app.world, popup).is_none()),
            );
        }
    }
    assert_eq!(missing, Vec::<String>::new(), "the document lacks these elements");
    titles.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(
        titles.into_iter().map(|(_, label)| label).collect::<Vec<_>>(),
        menus.into_iter().map(|menu| menu.label).collect::<Vec<_>>(),
        "the titles stand in the menus' order"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Menu shortcuts name keys by their W3C code (`Keyboard/KeyS`), and the
/// row shows the short label a user reads ("S").
#[test]
fn menu_shortcut_labels_use_short_key_names() {
    let primary = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    for (group, id, key, shift, label) in [
        ("menu-file", "open-world", "Keyboard/KeyO", false, "O"),
        ("menu-file", "save-as", "Keyboard/KeyS", true, "Shift+S"),
        ("menu-edit", "undo", "Keyboard/KeyZ", false, "Z"),
        ("menu-edit", "project-settings", "Keyboard/Comma", false, ","),
    ] {
        assert_eq!(
            item(&app, id).unwrap().shortcut,
            Some(WindowShortcut::new(key, true, shift)),
            "{id}"
        );
        assert_eq!(
            row_text(&app, entity, group, id, "shortcut"),
            format!("{primary}+{label}"),
            "{id}"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A project type reads as its own name. The engine's render texture, stored
/// under a catalog key, reads as a name while its command keeps the key.
#[test]
fn new_data_asset_items_show_labels_and_command_the_stored_types() {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorRef, FieldType,
    };
    initialize_editor_registry();
    let thread = SessionThread::spawn(|| {
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Screen").unwrap(),
            "Screen",
            "Screen",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        descriptor.fields.push(acacia_api_desc::field_descriptor!(
            "target",
            "target",
            FieldType::AssetRef {
                asset_type: Some(DescriptorRef::new(
                    DescriptorKey::new("acacia.render.rendertexture").unwrap(),
                )),
            },
        ));
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        let mut state = acacia_editor::state::EditorState::default();
        state.set_component_manifest(manifest);
        state.set_data_asset_type_names(vec!["WeaponStatsData".into()]);
        acacia_editor::session::EditorSession::from_state(state)
    })
    .unwrap();
    let (mut app, thread, _entity) = fixture_from(thread);
    run_until_idle(&mut app);
    let shown: Vec<_> = menu(&app, "menu-data-assets")
        .unwrap()
        .entries
        .iter()
        .map(|entry| match entry {
            WindowMenuEntry::Item(item) => (item.id.clone(), item.label.clone()),
            other => panic!("the types are items: {other:?}"),
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("asset:data:WeaponStatsData".to_owned(), "WeaponStatsData".to_owned()),
            (
                "asset:data:acacia.render.rendertexture".to_owned(),
                "Render Texture".to_owned()
            ),
        ]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
