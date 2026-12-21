//! Slint's tooltips on the editor: what a control does, shown while the
//! pointer rests on it, one at a time.

use super::*;
use acacia_editor_ui::dock::EditorDock;

/// Rest the pointer at `point` in the main window and let it settle.
pub(super) fn rest(app: &mut App, point: [f32; 2]) {
    pointer_frame(app, point, false);
    run_until_idle(app);
}

/// The words of the tooltip open on `entity`, and its classes, when one is.
pub(super) fn shown(app: &App, entity: acacia_core::Entity) -> Option<(String, Vec<String>)> {
    let store = app.world.resource::<UIDocumentStore>();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let view = views.tree(store.get(entity).unwrap());
    let mut open = view
        .pre_order()
        .filter(|&node| view.is_open_popup(node) && view.classes(node).iter().any(|class| class == "tooltip"));
    let tooltip = open.next()?;
    assert_eq!(open.next(), None, "one tooltip at a time");
    Some((words(view, tooltip), view.classes(tooltip).to_vec()))
}

/// The words a tooltip shows.
fn words(view: acacia_ui_mount::UITreeView<'_, '_>, node: acacia_core::Entity) -> String {
    if view.classes(node).iter().any(|class| class == "tooltip-text") {
        return text(view, node);
    }
    view.children(node).iter().map(|&child| words(view, child)).collect()
}

/// The text of `node` and everything inside it.
fn text(view: acacia_ui_mount::UITreeView<'_, '_>, node: acacia_core::Entity) -> String {
    let own = view.text(node).unwrap_or_default().to_owned();
    view.children(node)
        .iter()
        .fold(own, |words, &child| words + &text(view, child))
}

/// The words shown while the pointer rests on the middle of `element`.
pub(super) fn hint(app: &mut App, entity: acacia_core::Entity, element: acacia_ui_api::UIElementId) -> Option<String> {
    let point = hierarchy::center(app, entity, element);
    rest(app, point);
    shown(app, entity).map(|(words, _)| words)
}

/// The element `local` of the item `key` of the collection `view`.
fn item(app: &App, entity: acacia_core::Entity, view: &str, key: &str, local: &str) -> acacia_ui_api::UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, view).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

fn element(app: &App, entity: acacia_core::Entity, id: &str) -> acacia_ui_api::UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    store.get(entity).unwrap().element_handle(&app.world, id).unwrap()
}

/// Each transport button says what pressing it does, and a disabled one
/// still says it.
#[test]
fn transport_buttons_say_what_they_do_even_when_disabled() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    for (id, words) in [
        ("world-transport-play", "Enter play mode"),
        ("world-transport-pause", "Pause play mode"),
        ("world-transport-step", "Step one frame"),
    ] {
        let button = element(&app, entity, id);
        assert_eq!(hint(&mut app, entity, button).as_deref(), Some(words));
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A dock tab offers to drag the panel it shows, or to show the one it names.
#[test]
fn dock_tabs_name_the_drag_or_the_selection() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let tabs: Vec<_> = app.world.resource::<EditorDock>().frames[&0]
        .leaves
        .iter()
        .flat_map(|leaf| leaf.tabs.clone())
        .collect();
    assert!(tabs.iter().any(|tab| tab.active) && tabs.iter().any(|tab| !tab.active));
    for tab in tabs {
        let words = if tab.active {
            format!("Drag to dock {}", tab.title)
        } else {
            format!("Select {}", tab.title)
        };
        let element = item(&app, entity, "dock-tabs", &tab.panel_id, "dock-tab");
        assert_eq!(hint(&mut app, entity, element), Some(words));
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A tab's hint closes once the pointer leaves the window, as it does when the
/// pointer moves off the tab inside it.
#[test]
fn a_tab_hint_closes_when_the_pointer_leaves_the_window() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let element = item(&app, entity, "dock-tabs", "log", "dock-tab");
    let point = hierarchy::center(&app, entity, element);
    rest(&mut app, point);
    assert!(shown(&app, entity).is_some());
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::PointerLeft {
            pointer: acacia_window::PointerId::MOUSE,
            ends_press: false,
        },
    });
    app.update();
    assert_eq!(shown(&app, entity), None);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A dragged tab hides its hint, as Slint's tabs do while a panel is dragged,
/// and the drag still ends where it is dropped.
#[test]
fn a_dragged_tab_hides_its_hint() {
    use acacia_editor_ui::dock::DockAction;
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let element = item(&app, entity, "dock-tabs", "log", "dock-tab");
    let point = hierarchy::center(&app, entity, element);
    rest(&mut app, point);
    assert!(shown(&app, entity).is_some());
    let further = [point[0] + 40.0, point[1]];
    for (point, held) in [
        (point, true),
        ([point[0] + 20.0, point[1]], true),
        (further, true),
        (further, true),
    ] {
        pointer_frame(&mut app, point, held);
    }
    assert_eq!(shown(&app, entity), None);
    pointer_frame(&mut app, further, false);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(&mut app);
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert!(matches!(
        requests.last().map(|request| &request.action),
        Some(DockAction::FinishPanelDrag(_))
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A gutter offers to resize the panels beside it, to the right of a
/// vertical one and below a horizontal one.
#[test]
fn splitters_offer_to_resize_on_their_own_side() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let splitters: Vec<_> = app.world.resource::<EditorDock>().frames[&0]
        .splitters
        .iter()
        .map(|splitter| splitter.vertical)
        .collect();
    assert!(splitters.contains(&true) && splitters.contains(&false));
    for (index, vertical) in splitters.into_iter().enumerate() {
        let key = index.to_string();
        let element = item(&app, entity, "dock-splitters", &key, "dock-splitter");
        let point = hierarchy::center(&app, entity, element);
        rest(&mut app, point);
        let (words, _) = shown(&app, entity).unwrap();
        assert_eq!(words, "Drag to resize panels");
        let side = {
            let store = app.world.resource::<UIDocumentStore>();
            let doc = store.get(entity).unwrap();
            let views = acacia_ui_mount::UIWorldViews::new(&app.world);
            let view = views.tree(doc);
            doc.popups
                .iter()
                .find(|popup| view.classes(popup.node).iter().any(|c| c == "splitter-tip"))
                .map(acacia_ui_mount::OpenPopup::side)
        };
        let expected = if vertical {
            acacia_ui_api::UIPopupSide::Right
        } else {
            acacia_ui_api::UIPopupSide::Bottom
        };
        assert_eq!(side, Some(expected), "vertical={vertical}");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A section's chevron says which way it folds the section, and a field's
/// control says what pressing it does to the field.
#[test]
fn inspector_chevrons_and_fields_say_what_they_do() {
    crate::initialize_editor_registry();
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Hints").unwrap(),
            "Hints",
            "Hints",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        for (key, ty) in [
            ("flag", FieldType::Bool),
            (
                "mode",
                FieldType::Enum {
                    variants: vec!["One".into(), "Two".into()],
                    values: Vec::new(),
                },
            ),
        ] {
            descriptor.fields.push(acacia_api_desc::field_descriptor!(key, key, ty));
        }
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let node = session.snapshot().selected_node_id;
        assert!(session.attach_component_to_node(&node, "Hints").is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    let rows = fields::panel(&thread).rows;
    for (key, local, verb) in [("flag", "field-toggle", "Toggle"), ("mode", "field-picker", "Choose")] {
        let index = rows.iter().position(|row| row.field_key == key).unwrap();
        let row = rows[index].clone();
        fields::scroll(&mut app, entity, index as f32 * 26.0);
        let control = fields::element(&app, entity, &row, local);
        assert_eq!(hint(&mut app, entity, control), Some(format!("{verb} {}", row.name)));
    }
    let index = rows
        .iter()
        .position(|row| row.editor_kind == "section-header" && row.group == "Hints")
        .unwrap();
    let header = rows[index].clone();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let mut collapsed = header.collapsed;
    for _ in 0..2 {
        let header = fields::panel(&thread)
            .rows
            .into_iter()
            .find(|row| row.editor_kind == "section-header" && row.group == "Hints")
            .unwrap();
        assert_eq!(header.collapsed, collapsed, "the chevron folds its section");
        let chevron = fields::element(&app, entity, &header, "field-section");
        let words = if collapsed {
            "Expand section"
        } else {
            "Collapse section"
        };
        assert_eq!(hint(&mut app, entity, chevron).as_deref(), Some(words));
        let point = hierarchy::center(&app, entity, chevron);
        click_at(&mut app, point);
        collapsed = !collapsed;
    }
    // A click on the title folds it too, as Slint's title area does, and the
    // title has no hint of its own.
    let header = fields::panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.editor_kind == "section-header" && row.group == "Hints")
        .unwrap();
    let title = fields::element(&app, entity, &header, "field-fold");
    assert_eq!(hint(&mut app, entity, title), None);
    let point = hierarchy::center(&app, entity, title);
    click_at(&mut app, point);
    let header = fields::panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.editor_kind == "section-header" && row.group == "Hints")
        .unwrap();
    assert_eq!(header.collapsed, !collapsed, "the title folds its section");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A hierarchy row with nothing to report says nothing, and its chevron says
/// which way it folds the row.
#[test]
fn hierarchy_chevrons_say_which_way_they_fold() {
    let (mut app, thread, entity) = fixture();
    let (parent, _child) = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let parent = session.snapshot().selected_node_id;
            assert!(session.create_node().is_success());
            (parent, session.snapshot().selected_node_id)
        })
        .unwrap();
    run_until_idle(&mut app);
    let label = hierarchy::source(&app, entity, &parent, "hierarchy-label").element;
    assert_eq!(hint(&mut app, entity, label), None);
    let chevron = hierarchy::source(&app, entity, &parent, "hierarchy-disclosure").element;
    assert_eq!(hint(&mut app, entity, chevron).as_deref(), Some("Collapse"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
