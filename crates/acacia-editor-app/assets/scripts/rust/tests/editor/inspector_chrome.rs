//! The inspector's header, section headers, action band and component picker,
//! as Slint's inspector draws and answers them.

use super::*;
use acacia_editor::presentation::inspector::InspectorRow;
use acacia_ui_api::UiElementId;

fn binding(
    app: &App,
    entity: acacia_core::Entity,
    name: &str,
) -> Option<acacia_ui::UiBindingValue> {
    acacia_ui::presentation_binding(
        app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
        acacia_ui_api::UiBindingId::from_name(name),
    )
    .unwrap()
}

fn visible(app: &App, entity: acacia_core::Entity, element: UiElementId) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui::presentation_visible(store.get(entity).unwrap(), element).unwrap()
}

fn named(app: &App, entity: acacia_core::Entity, id: &str) -> UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    store.get(entity).unwrap().element_handle(id).unwrap()
}

fn focused(app: &App) -> Option<UiElementId> {
    app.world
        .resource::<acacia_ui::script::UiPresentationSnapshot>()
        .documents()[0]
        .focused
        .get()
}

fn popup_open(app: &App, entity: acacia_core::Entity, popup: &str) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.view().is_open_popup(
        document
            .resolve(document.element_handle(popup).unwrap())
            .unwrap(),
    )
}

/// The inspector row of `kind`, scrolled into view.
fn shown_row(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    kind: &str,
) -> InspectorRow {
    let rows = fields::panel(thread).rows;
    let index = rows.iter().position(|row| row.editor_kind == kind).unwrap();
    fields::scroll(app, entity, index as f32 * 26.0);
    rows[index].clone()
}

fn secondary(app: &mut App, point: [f32; 2]) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["RightButton"]);
    app.update();
    pointer_frame(app, point, false);
    run_until_idle(app);
}

fn escape(app: &mut App) {
    viewport::keys(app, &[("Escape", true), ("Escape", false)]);
}

fn tab(app: &mut App) {
    viewport::keys(app, &[("Tab", true), ("Tab", false)]);
}

fn node(thread: &SessionThread) -> String {
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
        .unwrap()
}

pub(super) fn open_picker(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity) {
    let actions = shown_row(app, thread, entity, "inspector-actions");
    let add = fields::element(app, entity, &actions, "inspector-add");
    let point = hierarchy::center(app, entity, add);
    click_at(app, point);
    assert!(popup_open(app, entity, "component-picker-popup"));
}

/// Types `text` into the open component picker's search.
pub(super) fn search_picker(app: &mut App, entity: acacia_core::Entity, text: &str) {
    let source = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let filter = document.element_handle("component-filter").unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(filter).unwrap())
    };
    type_field(app, entity, &source, text);
}

/// The component picker row keyed `key` ("kind\nvalue"), if it is listed.
fn picker_option(app: &App, entity: acacia_core::Entity, key: &str) -> Option<UiElementId> {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.collection_item_handle(
        document.element_handle("component-options").unwrap(),
        &acacia_ui::UiSelectionKey::Text(key.into()),
        "component-option",
    )
}

/// Several selected nodes read "Multiple Nodes" in a read-only name, their
/// enabled box takes no presses, and the action band holds Slint's note in
/// place of Add Component.
#[test]
fn multi_selection_reads_multiple_nodes_and_disables_component_editing() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = hierarchy::roots(&thread);
    thread
        .handle()
        .command(move |session| session.select_nodes(&[first, second]))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(
        binding(&app, entity, "inspector-title"),
        Some(acacia_ui::UiBindingValue::Text("Multiple Nodes".into()))
    );
    for (name, value) in [
        ("inspector-name-readonly", true),
        ("inspector-enabled-editable", false),
        ("inspector-empty", false),
    ] {
        assert_eq!(
            binding(&app, entity, name),
            Some(acacia_ui::UiBindingValue::Boolean(value)),
            "{name}"
        );
    }
    let actions = shown_row(&mut app, &thread, entity, "inspector-actions");
    let note = fields::element(&app, entity, &actions, "inspector-multi-note");
    let add = fields::element(&app, entity, &actions, "inspector-add");
    assert!(visible(&app, entity, note));
    assert!(!visible(&app, entity, add));
    thread
        .handle()
        .command(|session| session.clear_selection())
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(
        binding(&app, entity, "inspector-empty"),
        Some(acacia_ui::UiBindingValue::Boolean(true))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The picker opens over the in-band Add Component button with its search
/// focused. The first Escape leaves the search, the second closes the picker
/// and clears the node selection; the close button keeps the selection.
#[test]
fn component_picker_escape_leaves_the_search_then_closes_and_clears_the_selection() {
    let (mut app, thread, entity) = fixture();
    let selected = node(&thread);
    run_until_idle(&mut app);
    open_picker(&mut app, &thread, entity);
    let filter = named(&app, entity, "component-filter");
    assert_eq!(focused(&app), Some(filter));
    escape(&mut app);
    assert!(popup_open(&app, entity, "component-picker-popup"));
    assert_eq!(focused(&app), None);
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![selected.clone()]
    );
    escape(&mut app);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());

    let selected = node(&thread);
    run_until_idle(&mut app);
    open_picker(&mut app, &thread, entity);
    let close = menus::point(&app, entity, "component-cancel", None);
    click_at(&mut app, close);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![selected]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The picker opens at the top of its list every time, as Slint builds the
/// popup's content anew on each show.
#[test]
fn component_picker_reopens_at_the_top_of_its_list() {
    let (mut app, thread, entity) = fixture();
    node(&thread);
    run_until_idle(&mut app);
    open_picker(&mut app, &thread, entity);
    let options = named(&app, entity, "component-options");
    let offset = |app: &App| {
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .element(options)
            .unwrap()
            .scroll_y
    };
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .set_scroll_offset(options, [0.0, 76.0]);
    run_until_idle(&mut app);
    assert!(offset(&app) > 0.0, "the list must scroll: {}", offset(&app));
    let close = menus::point(&app, entity, "component-cancel", None);
    click_at(&mut app, close);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    open_picker(&mut app, &thread, entity);
    assert_eq!(offset(&app), 0.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A search narrows the picker's rows and a chosen row attaches that
/// component; a new selection closes the picker.
#[test]
fn component_picker_search_attaches_the_chosen_component_and_closes_on_selection_change() {
    let (mut app, thread, entity) = fixture();
    node(&thread);
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    open_picker(&mut app, &thread, entity);
    search_picker(&mut app, entity, "RenderLayers");
    let option = picker_option(&app, entity, "Component\nRenderLayers").unwrap();
    let point = hierarchy::center(&app, entity, option);
    click_at(&mut app, point);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    let snapshot = thread.handle().read().snapshot;
    assert!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
            .unwrap()
            .components
            .contains_key("RenderLayers")
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    run_until_idle(&mut app);
    open_picker(&mut app, &thread, entity);
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    run_until_idle(&mut app);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Unfiltered, the picker heads each group with its label, and a header takes
/// no press; a search drops the headers for a flat list.
#[test]
fn component_picker_heads_its_groups_until_a_search_flattens_them() {
    let (mut app, thread, entity) = fixture();
    node(&thread);
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    open_picker(&mut app, &thread, entity);
    let rows = acacia_editor::presentation::options::component_options(
        &thread.handle().read().snapshot,
        "",
    );
    let group = &rows[0];
    assert_eq!(
        group.kind,
        acacia_editor::presentation::options::COMPONENT_GROUP_KIND
    );
    let header_key = format!("{}\n{}", group.kind, group.value);
    let header = picker_option(&app, entity, &header_key).expect("the first header");
    let point = hierarchy::center(&app, entity, header);
    click_at(&mut app, point);
    assert!(popup_open(&app, entity, "component-picker-popup"));
    assert_eq!(thread.handle().read().snapshot.nodes, before);

    search_picker(&mut app, entity, "RenderLayers");
    assert!(picker_option(&app, entity, "Component\nRenderLayers").is_some());
    assert!(picker_option(&app, entity, &header_key).is_none());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The component menu opens from a secondary press on the section title, not
/// on the chevron, as Slint's header keeps the chevron's press for itself.
#[test]
fn a_secondary_press_raises_the_component_menu_from_the_title_only() {
    let (mut app, thread, entity) = fixture();
    let id = node(&thread);
    thread
        .handle()
        .command(move |session| session.attach_component_to_node(&id, "RenderLayers"))
        .unwrap();
    run_until_idle(&mut app);
    let rows = fields::panel(&thread).rows;
    let index = rows
        .iter()
        .position(|row| row.component == "RenderLayers" && row.editor_kind == "section-header")
        .unwrap();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let header = rows[index].clone();
    let chevron = fields::element(&app, entity, &header, "field-section");
    let point = hierarchy::center(&app, entity, chevron);
    secondary(&mut app, point);
    assert!(!popup_open(&app, entity, "inspector-component-menu"));
    let title = fields::element(&app, entity, &header, "field-fold");
    let point = hierarchy::center(&app, entity, title);
    secondary(&mut app, point);
    assert!(popup_open(&app, entity, "inspector-component-menu"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Tab from the name field lands on Position X, then Y, as Slint's focus
/// chain runs through the inspector.
#[test]
fn tab_from_the_name_field_walks_into_the_position_channels() {
    let (mut app, thread, entity) = fixture();
    node(&thread);
    run_until_idle(&mut app);
    let name = named(&app, entity, "inspector-name");
    let point = hierarchy::center(&app, entity, name);
    click_at(&mut app, point);
    assert_eq!(focused(&app), Some(name));
    let row = fields::panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "position")
        .unwrap();
    for channel in ["field-channel-0", "field-channel-1"] {
        tab(&mut app);
        assert_eq!(
            focused(&app),
            Some(fields::element(&app, entity, &row, channel)),
            "{channel}"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A node with a custom component of a number, a checkbox, a dropdown and a
/// number, in that order.
pub(super) fn mixed() -> (App, SessionThread, acacia_core::Entity) {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
    };
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Mixed").unwrap(),
            "Mixed",
            "Mixed",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        for (key, ty) in [
            ("before", FieldType::I64),
            ("flag", FieldType::Bool),
            (
                "mode",
                FieldType::Enum {
                    variants: vec!["One".into(), "Two".into()],
                    values: Vec::new(),
                },
            ),
            ("after", FieldType::I64),
        ] {
            descriptor
                .fields
                .push(acacia_api_desc::field_descriptor!(key, key, ty));
        }
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let node = session.snapshot().selected_node_id;
        assert!(
            session
                .attach_component_to_node(&node, "Mixed")
                .is_success()
        );
        session
    })
    .unwrap();
    fixture_from(thread)
}

/// Tab passes over a checkbox and a dropdown to the next text field, and
/// Shift+Tab comes back, as Slint's MonoCheck and ComboField take no focus.
#[test]
fn tab_passes_over_inspector_checkboxes_and_dropdowns() {
    let (mut app, thread, entity) = mixed();
    let rows = fields::panel(&thread).rows;
    let index = rows
        .iter()
        .position(|row| row.field_key == "before")
        .unwrap();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let control = |app: &App, key: &str, local: &str| {
        let row = rows.iter().find(|row| row.field_key == key).unwrap();
        fields::element(app, entity, row, local)
    };
    let before = control(&app, "before", "field-value");
    let after = control(&app, "after", "field-value");
    let skipped = [
        control(&app, "flag", "field-toggle"),
        control(&app, "mode", "field-picker"),
    ];
    let point = hierarchy::center(&app, entity, before);
    click_at(&mut app, point);
    assert_eq!(focused(&app), Some(before));
    tab(&mut app);
    let forward = focused(&app);
    let point = hierarchy::center(&app, entity, after);
    click_at(&mut app, point);
    viewport::keys(&mut app, &[("ShiftLeft", true), ("Tab", true)]);
    viewport::keys(&mut app, &[("Tab", false), ("ShiftLeft", false)]);
    let backward = focused(&app);
    assert_eq!(
        (forward, backward),
        (Some(after), Some(before)),
        "skipped {skipped:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Escape in an untouched inspector field leaves it and keeps the node
/// selected, as Slint's field clears its focus on Escape; with nothing
/// focused, Tab starts again at the hierarchy filter.
#[test]
fn escape_leaves_an_inspector_field_and_keeps_the_selection() {
    let (mut app, thread, entity) = fixture();
    let selected = node(&thread);
    run_until_idle(&mut app);
    let name = named(&app, entity, "inspector-name");
    let point = hierarchy::center(&app, entity, name);
    click_at(&mut app, point);
    tab(&mut app);
    assert!(focused(&app).is_some_and(|element| element != name));
    escape(&mut app);
    assert_eq!(focused(&app), None);
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![selected]
    );
    tab(&mut app);
    assert_eq!(focused(&app), Some(named(&app, entity, "hierarchy-filter")));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A new inspector target keeps the list's scroll offset, as Slint's
/// inspector list does when the selection moves between nodes.
#[test]
fn the_inspector_keeps_its_scroll_offset_when_the_target_changes() {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
    };
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Wide").unwrap(),
            "Wide",
            "Wide",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        for index in 0..40 {
            descriptor.fields.push(acacia_api_desc::field_descriptor!(
                format!("value{index}"),
                format!("Value {index}"),
                FieldType::F32
            ));
        }
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    let (first, second) = thread
        .handle()
        .with_session(|session| {
            let mut ids = Vec::new();
            for _ in 0..2 {
                session.clear_selection();
                assert!(session.create_node().is_success());
                let id = session.snapshot().selected_node_id;
                assert!(session.attach_component_to_node(&id, "Wide").is_success());
                ids.push(id);
            }
            (ids[0].clone(), ids[1].clone())
        })
        .unwrap();
    thread
        .handle()
        .command(move |session| session.select_node(&first))
        .unwrap();
    run_until_idle(&mut app);
    fields::scroll(&mut app, entity, 120.0);
    let view = named(&app, entity, "inspector-fields");
    let offset = |app: &App| {
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .element(view)
            .unwrap()
            .scroll_y
    };
    let before = offset(&app);
    assert!(before > 0.0, "the inspector must scroll: {before}");
    thread
        .handle()
        .command(move |session| session.select_node(&second))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(offset(&app), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint renames an asset in the Inspector header alone: the field keeps what
/// is typed into it, and Enter renames the asset to that.
#[test]
fn the_inspector_name_keeps_what_is_typed_and_enter_renames_the_asset() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    thread
        .handle()
        .command(|session| session.select_asset_structure_row(""))
        .unwrap();
    run_until_idle(&mut app);
    let target = fields::panel(&thread).target;
    assert_eq!(target.target_type, "asset");
    let renamed = format!("New{}", target.name);
    let name = named(&app, entity, "inspector-name");
    let point = hierarchy::center(&app, entity, name);
    click_at(&mut app, point);
    assert_eq!(focused(&app), Some(name));
    viewport::keys(&mut app, &[("Home", true), ("Home", false)]);
    hierarchy_rows::type_text(&mut app, "New");
    {
        let store = app.world.resource::<UiDocumentStore>();
        let text = acacia_ui::presentation_text(store.get(entity).unwrap(), name).unwrap();
        assert_eq!(text, renamed);
    }
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    assert_eq!(asset.name, renamed);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A component without fields shows its section header alone: Y Sort's header
/// still folds and raises its remove menu, and no empty row follows it.
#[test]
fn a_fieldless_component_shows_its_header_alone() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            let (result, _) = session.create_node_with_preset(
                "Sorted",
                &["YSort"],
                acacia_editor::state::NodeDimension::D2,
            );
            assert!(result.is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let header = |thread: &SessionThread| {
        let rows = fields::panel(thread).rows;
        let kinds: Vec<&str> = rows
            .iter()
            .filter(|row| row.component == "YSort")
            .map(|row| row.editor_kind.as_str())
            .collect();
        assert_eq!(kinds, ["section-header"], "the Y Sort section's rows");
        let index = rows
            .iter()
            .position(|row| row.component == "YSort")
            .unwrap();
        (index, rows[index].clone())
    };
    let (index, row) = header(&thread);
    assert_eq!(row.group, "Y Sort");
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let title = fields::element(&app, entity, &row, "field-fold");
    assert!(visible(&app, entity, title));
    let point = hierarchy::center(&app, entity, title);
    click_at(&mut app, point);
    assert!(header(&thread).1.collapsed, "the title folds the section");
    click_at(&mut app, point);
    assert!(!header(&thread).1.collapsed, "a second press unfolds it");
    secondary(&mut app, point);
    let remove = menus::point(
        &app,
        entity,
        "inspector-component-menu",
        Some("inspector-remove-component"),
    );
    click_at(&mut app, remove);
    assert!(
        !fields::panel(&thread)
            .rows
            .iter()
            .any(|row| row.component == "YSort")
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
