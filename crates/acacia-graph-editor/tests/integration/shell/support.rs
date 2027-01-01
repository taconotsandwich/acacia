//! The shell's test helpers the Graph panel's tests use.

use super::{App, PRIMARY_WINDOW_ID, UIDocumentStore, host_frame, run_until_idle};

pub(crate) fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, if pressed { &["LeftButton"] } else { &[] });
    host_frame(app);
}

pub(crate) fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Give the window focus or take it away, as the platform reports either.
pub(crate) fn window_focus(app: &mut App, focused: bool) {
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(focused),
        });
}

pub(crate) fn type_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: &acacia_ui_mount::UIActionSource,
    value: &str,
) {
    {
        UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, document| {
            acacia_ui_mount::set_presentation_text(world, document, source.node, value).unwrap();
            let world_ref = &*world;
            let mut queue = world_ref
                .resources()
                .borrow_mut::<acacia_events::EngineEventQueue>()
                .unwrap();
            queue.begin_frame();
            let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
            assert!(stream.push_mounted(
                world_ref,
                document,
                entity,
                source.clone(),
                acacia_core::WindowId::PRIMARY,
                acacia_ui_api::UIEventKey::input(acacia_ui_api::UIPropertyId::TEXT),
                acacia_ui_api::UIActionModifiers::NONE,
                acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(
                    acacia_ui_api::UIValue::Text(value.to_owned())
                ))
            ));
        })
        .unwrap();
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(app);
}

pub(crate) mod activity {
    use super::*;
    use acacia_ui_api::UICollectionId;

    pub(crate) fn rows(app: &App, canvas: acacia_core::Entity, name: &str) -> Vec<acacia_ui_mount::UICollectionRecord> {
        let store = app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_collection(store.get(canvas).unwrap(), UICollectionId::from_name(name)).unwrap()
    }
}

pub(crate) mod asset_preview {
    use super::*;
    use acacia_editor_ui::dock::EditorDock;

    pub(crate) fn show(app: &mut App, old: &str, panel: &str) {
        let mut editor_dock = app.world.resource_mut::<EditorDock>();
        let frame = editor_dock.frames.get_mut(&0).unwrap();
        let leaf = frame.leaves.iter_mut().find(|leaf| leaf.selected_panel == old).unwrap();
        leaf.selected_panel = panel.into();
        run_until_idle(app);
    }
}

pub(crate) mod menu_items {
    use super::*;
    use acacia_ui_api::UICollectionFieldId;

    /// The text a row of `group` shows in `field`.
    pub(crate) fn row_text(app: &App, entity: acacia_core::Entity, group: &str, key: &str, field: &str) -> String {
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
}

pub(crate) mod menus {
    use super::*;
    use acacia_ui_mount::UISelectionKey;

    pub(crate) fn point(app: &App, entity: acacia_core::Entity, popup: &str, item: Option<&str>) -> [f32; 2] {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let element = document.element_handle(&app.world, popup).unwrap();
        let element = item
            .map(|key| {
                document
                    .collection_item_handle(&app.world, element, &UISelectionKey::Text(key.into()), "menu-command")
                    .unwrap()
            })
            .unwrap_or(element);
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    }

    pub(crate) fn open(app: &mut App, entity: acacia_core::Entity, name: &str) {
        let point = point(app, entity, &format!("{name}-open"), None);
        click_at(app, point);
    }
}

pub(crate) mod tooltips {
    use super::*;

    /// Rest the pointer at `point` in the main window and let it settle.
    pub(crate) fn rest(app: &mut App, point: [f32; 2]) {
        pointer_frame(app, point, false);
        run_until_idle(app);
    }

    /// The words of the tooltip open on `entity`, and its classes, when one is.
    pub(crate) fn shown(app: &App, entity: acacia_core::Entity) -> Option<(String, Vec<String>)> {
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
}

pub(crate) mod viewport {
    use super::*;
    use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

    pub(crate) fn keys(app: &mut App, edges: &[(&str, bool)]) {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for (key, pressed) in edges {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{key}"),
                    pressed: *pressed,
                },
            });
        }
        run_until_idle(app);
    }
}
