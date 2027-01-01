//! The inspector's header, section headers, action band and component picker,
//! as Slint's inspector draws and answers them.

use super::*;
use acacia_core::Entity;
use acacia_editor::presentation::inspector::InspectorRow;

fn binding(app: &App, entity: acacia_core::Entity, name: &str) -> Option<acacia_ui_mount::UIBindingValue> {
    acacia_ui_mount::presentation_binding(
        app.world.resource::<UIDocumentStore>().get(entity).unwrap(),
        acacia_ui_api::UIBindingId::from_name(name),
    )
    .unwrap()
}

fn visible(app: &App, entity: Entity, element: Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    !acacia_ui_mount::presentation_hidden(&app.world, store.get(entity).unwrap(), element).unwrap()
}

fn named(app: &App, entity: Entity, id: &str) -> Entity {
    let store = app.world.resource::<UIDocumentStore>();
    store.get(entity).unwrap().element_handle(&app.world, id).unwrap()
}

fn focused(app: &App) -> Option<Entity> {
    app.world
        .resource::<UIDocumentStore>()
        .iter()
        .next()
        .and_then(|(_, doc)| doc.focused_node)
}

fn popup_open(app: &App, entity: acacia_core::Entity, popup: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    views.tree(document).is_open_popup(
        document
            .resolve(&app.world, document.element_handle(&app.world, popup).unwrap())
            .unwrap(),
    )
}

/// The inspector row of `kind`, scrolled into view.
fn shown_row(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity, kind: &str) -> InspectorRow {
    let rows = fields::panel(thread).rows;
    let index = rows.iter().position(|row| row.editor_kind == kind).unwrap();
    fields::scroll(app, entity, index as f32 * 26.0);
    rows[index].clone()
}

fn secondary(app: &mut App, point: [f32; 2]) {
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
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
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let filter = document.element_handle(&app.world, "component-filter").unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, filter).unwrap())
    };
    type_field(app, entity, &source, text);
}

/// The component picker row keyed `key` ("kind\nvalue"), if it is listed.
fn picker_option(app: &App, entity: Entity, key: &str) -> Option<Entity> {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document.collection_item_handle(
        &app.world,
        document.element_handle(&app.world, "component-options").unwrap(),
        &acacia_ui_mount::UISelectionKey::Text(key.into()),
        "component-option",
    )
}

/// Several selected nodes read "Multiple Nodes" in a read-only name, show only
/// their shared components with "-" for differing fields, allow editing across
/// all selected nodes in one undo step, and allow Add Component across all
/// selected nodes in one undo step.
#[test]
fn multi_selection_edits_shared_components_and_adds_components_in_one_undo() {
    crate::initialize_editor_registry();
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue, FieldType,
    };
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let mut shared = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Shared").unwrap(),
            "Shared",
            "Shared",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        for (key, ty, default) in [
            ("before", FieldType::I64, DescriptorValue::new(1)),
            (
                "mode",
                FieldType::Enum {
                    variants: vec!["One".into(), "Two".into()],
                    values: Vec::new(),
                },
                DescriptorValue::new("One"),
            ),
            ("after", FieldType::I64, DescriptorValue::new(7)),
        ] {
            let mut field = acacia_api_desc::field_descriptor!(key, key, ty);
            field.default_value = Some(default);
            shared.fields.push(field);
        }
        let only_a = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.OnlyA").unwrap(),
            "OnlyA",
            "Only A",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        let only_b = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.OnlyB").unwrap(),
            "OnlyB",
            "Only B",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        let extra = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Extra").unwrap(),
            "Extra",
            "Extra",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components = vec![shared, only_a, only_b, extra];
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    let (first, second) = thread
        .handle()
        .with_session(|session| {
            session.clear_selection();
            assert!(session.create_node().is_success());
            let first = session.snapshot().selected_node_id;
            session.clear_selection();
            assert!(session.create_node().is_success());
            let second = session.snapshot().selected_node_id;
            assert!(session.attach_component_to_node(&first, "Shared").is_success());
            assert!(session.attach_component_to_node(&second, "Shared").is_success());
            assert!(session.attach_component_to_node(&first, "OnlyA").is_success());
            assert!(session.attach_component_to_node(&second, "OnlyB").is_success());
            assert!(
                session
                    .set_node_component_field(&first, "Shared", "before", "1")
                    .is_success()
            );
            assert!(
                session
                    .set_node_component_field(&second, "Shared", "before", "2")
                    .is_success()
            );
            assert!(
                session
                    .set_node_component_field(&second, "Shared", "mode", "Two")
                    .is_success()
            );
            session.select_nodes(&[first.clone(), second.clone()]);
            (first, second)
        })
        .unwrap();
    run_until_idle(&mut app);

    assert_eq!(
        binding(&app, entity, "inspector-title"),
        Some(acacia_ui_mount::UIBindingValue::text("Multiple Nodes".into()))
    );
    for (name, value) in [
        ("inspector-name-readonly", true),
        ("inspector-enabled-editable", true),
        ("inspector-empty", false),
    ] {
        assert_eq!(
            binding(&app, entity, name),
            Some(acacia_ui_mount::UIBindingValue::boolean(value)),
            "{name}"
        );
    }

    let rows = fields::panel(&thread).rows;
    assert!(rows.iter().any(|row| row.component == "Shared"));
    assert!(!rows.iter().any(|row| row.component == "OnlyA"));
    assert!(!rows.iter().any(|row| row.component == "OnlyB"));

    let before_row = rows.iter().find(|row| row.field_key == "before").unwrap().clone();
    let mode_row = rows.iter().find(|row| row.field_key == "mode").unwrap().clone();
    let after_row = rows.iter().find(|row| row.field_key == "after").unwrap().clone();
    assert_eq!(before_row.value, "-");
    assert_eq!(mode_row.value, "-");
    assert_eq!(after_row.value, "7");

    let actions = shown_row(&mut app, &thread, entity, "inspector-actions");
    let note = fields::element(&app, entity, &actions, "inspector-multi-note");
    let add = fields::element(&app, entity, &actions, "inspector-add");
    assert!(!visible(&app, entity, note));
    assert!(visible(&app, entity, add));

    // Edit the mixed scalar field across both selected nodes and undo in one step.
    let before_index = rows.iter().position(|row| row.field_key == "before").unwrap();
    fields::scroll(&mut app, entity, before_index as f32 * 26.0);
    let input = fields::element(&app, entity, &before_row, "field-value");
    let source = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, input).unwrap())
    };
    type_field(&mut app, entity, &source, "42");
    submit_field(&mut app, entity, source);
    run_until_idle(&mut app);

    let read_before = |thread: &SessionThread, id: &str| {
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == id)
            .unwrap()
            .components["Shared"]["before"]
            .as_integer()
    };
    assert_eq!(read_before(&thread, &first), Some(42));
    assert_eq!(read_before(&thread, &second), Some(42));
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![first.clone(), second.clone()]
    );

    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(read_before(&thread, &first), Some(1));
    assert_eq!(read_before(&thread, &second), Some(2));
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![first.clone(), second.clone()]
    );

    // Add Component attaches to every selected node in one undo step.
    open_picker(&mut app, &thread, entity);
    search_picker(&mut app, entity, "Extra");
    let extra_option = picker_option(&app, entity, "Component\nExtra").expect("Extra option");
    let point = hierarchy::center(&app, entity, extra_option);
    click_at(&mut app, point);
    let has_extra = |thread: &SessionThread, id: &str| {
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == id)
            .unwrap()
            .components
            .contains_key("Extra")
    };
    assert!(has_extra(&thread, &first));
    assert!(has_extra(&thread, &second));
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![first.clone(), second.clone()]
    );

    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert!(!has_extra(&thread, &first));
    assert!(!has_extra(&thread, &second));
    assert_eq!(thread.handle().read().snapshot.selected_node_ids, vec![first, second]);

    thread.handle().command(|session| session.clear_selection()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(
        binding(&app, entity, "inspector-empty"),
        Some(acacia_ui_mount::UIBindingValue::boolean(true))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The picker opens over the in-band Add Component button with its search
/// focused. Escape closes the picker in one press without clearing the node
/// selection, and the close button keeps the selection as well.
#[test]
fn component_picker_escape_closes_and_keeps_the_selection() {
    let (mut app, thread, entity) = fixture();
    let selected = node(&thread);
    run_until_idle(&mut app);
    open_picker(&mut app, &thread, entity);
    let filter = named(&app, entity, "component-filter");
    assert_eq!(focused(&app), Some(filter));
    escape(&mut app);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![selected.clone()]
    );

    open_picker(&mut app, &thread, entity);
    let close = menus::point(&app, entity, "component-cancel", None);
    click_at(&mut app, close);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    assert_eq!(thread.handle().read().snapshot.selected_node_ids, vec![selected]);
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
    thread.handle().command(|session| session.create_node()).unwrap();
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
    let rows = acacia_editor::presentation::options::component_options(&thread.handle().read().snapshot, "");
    let group = &rows[0];
    assert_eq!(group.kind, acacia_editor::presentation::options::COMPONENT_GROUP_KIND);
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
    crate::initialize_editor_registry();
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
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
            descriptor.fields.push(acacia_api_desc::field_descriptor!(key, key, ty));
        }
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let node = session.snapshot().selected_node_id;
        assert!(session.attach_component_to_node(&node, "Mixed").is_success());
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
    let index = rows.iter().position(|row| row.field_key == "before").unwrap();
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
    assert_eq!((forward, backward), (Some(after), Some(before)), "skipped {skipped:?}");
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
    assert_eq!(thread.handle().read().snapshot.selected_node_ids, vec![selected]);
    tab(&mut app);
    assert_eq!(focused(&app), Some(named(&app, entity, "hierarchy-filter")));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A new inspector target keeps the list's scroll offset, as Slint's
/// inspector list does when the selection moves between nodes.
#[test]
fn the_inspector_keeps_its_scroll_offset_when_the_target_changes() {
    crate::initialize_editor_registry();
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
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
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        acacia_ui_mount::dom::ops::scroll_offset(&app.world, state, view).unwrap()[1]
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
        let store = app.world.resource::<UIDocumentStore>();
        let text = acacia_ui_mount::presentation_text(&app.world, store.get(entity).unwrap(), name).unwrap();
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

/// Boolean inspector checkboxes use the canonical 14x14 theme widget with no
/// dot `::before` pseudo-element, inset fill when unchecked, and accent fill
/// plus checkmark `::after` generated content when checked.
#[test]
fn inspector_checkbox_renders_as_canonical_theme_widget() {
    let (mut app, thread, entity) = mixed();
    let rows = fields::panel(&thread).rows;
    let index = rows.iter().position(|row| row.field_key == "flag").unwrap();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let toggle = fields::element(&app, entity, &rows[index], "field-toggle");

    let bg_color = |color: acacia_editor_theme::Rgba8| {
        acacia_core::Color::new(
            f32::from(color.red) / 255.0,
            f32::from(color.green) / 255.0,
            f32::from(color.blue) / 255.0,
            f32::from(color.alpha) / 255.0,
        )
    };

    // Unchecked state: 14x14 inset surface, no ::before dot and no ::after checkmark.
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document.resolve(&app.world, toggle).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, toggle).unwrap();
        assert_eq!((rect.width.get(), rect.height.get()), (14.0, 14.0));
        assert_eq!(
            document.style(&app.world, node).background_color,
            bg_color(acacia_editor_theme::FIELD_BG)
        );
        assert!(
            document
                .generated
                .get(node, acacia_ui_style::PseudoElement::Before)
                .is_none()
        );
        assert!(
            document
                .generated
                .get(node, acacia_ui_style::PseudoElement::After)
                .is_none()
        );
    }

    // Checked state: 14x14 accent fill, no ::before dot, and "✓" in ::after.
    let point = hierarchy::center(&app, entity, toggle);
    click_at(&mut app, point);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document.resolve(&app.world, toggle).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, toggle).unwrap();
        assert_eq!((rect.width.get(), rect.height.get()), (14.0, 14.0));
        assert_eq!(
            document.style(&app.world, node).background_color,
            bg_color(acacia_editor_theme::ACCENT)
        );
        assert!(
            document
                .generated
                .get(node, acacia_ui_style::PseudoElement::Before)
                .is_none()
        );
        let after = document
            .generated
            .get(node, acacia_ui_style::PseudoElement::After)
            .expect("checked checkbox renders a checkmark ::after box");
        assert_eq!(
            after.computed_style.content,
            acacia_ui_style::GeneratedContent::Text("✓".to_string())
        );
    }

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
