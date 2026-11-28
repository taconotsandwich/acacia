pub(crate) use acacia_app::App;
pub(crate) use acacia_editor_host::session_thread::SessionThread;
pub(crate) use acacia_ui_mount::UiDocumentStore;
pub(crate) use acacia_window::PRIMARY_WINDOW_ID;

use crate::{host_frame, run_until_idle};

pub(crate) fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        position,
        if pressed { &["LeftButton"] } else { &[] },
    );
    host_frame(app);
}

#[cfg(feature = "timeline")]
pub(crate) fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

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
    source: &acacia_ui_mount::UiActionSource,
    value: &str,
) {
    let store = app.world.resource_mut::<UiDocumentStore>();
    acacia_ui_mount::set_presentation_text(store.get_mut(entity).unwrap(), source.element, value)
        .unwrap();
    let stream = app.world.resource_mut::<acacia_ui_mount::UiActionStream>();
    stream.begin_frame();
    let value = stream.push_text(value).unwrap();
    assert!(stream.push(
        entity,
        source.clone(),
        0,
        acacia_ui_api::UiEventKey::change(acacia_ui_api::UiPropertyId::TEXT),
        acacia_ui_api::UiActionModifiers::EMPTY,
        acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Value(
            acacia_ui_api::UiValue::text(value)
        ))
    ));
    run_until_idle(app);
}

#[cfg(feature = "timeline")]
pub(crate) mod asset_preview {
    use super::*;
    use acacia_editor_ui::dock::EditorDock;

    pub(crate) fn show(app: &mut App, old: &str, panel: &str) {
        let frame = app
            .world
            .resource_mut::<EditorDock>()
            .frames
            .get_mut(&0)
            .unwrap();
        let leaf = frame
            .leaves
            .iter_mut()
            .find(|leaf| leaf.selected_panel == old)
            .unwrap();
        leaf.selected_panel = panel.into();
        run_until_idle(app);
    }
}

#[cfg(feature = "timeline")]
pub(crate) mod fields {
    use super::*;
    use acacia_editor::presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    };

    pub(crate) fn panel(thread: &SessionThread) -> InspectorPanel {
        let snapshot = thread.handle().read().snapshot;
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
    }

    pub(crate) fn element(
        app: &App,
        entity: acacia_core::Entity,
        row: &InspectorRow,
        local: &str,
    ) -> acacia_ui_api::UiElementId {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .collection_item_handle(
                document.element_handle("inspector-fields").unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(row.key.clone()),
                local,
            )
            .unwrap()
    }

    pub(crate) fn scroll(app: &mut App, entity: acacia_core::Entity, offset: f32) {
        let view = app
            .world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .element_handle("inspector-fields")
            .unwrap();
        app.world
            .resource_mut::<acacia_ui::script::UiPresentationCommands>()
            .set_scroll_offset(view, [0.0, offset]);
        for _ in 0..8 {
            app.update();
        }
    }
}

#[cfg(feature = "timeline")]
pub(crate) mod menus {
    use super::*;
    use acacia_ui_mount::UiSelectionKey;

    pub(crate) fn point(
        app: &App,
        entity: acacia_core::Entity,
        popup: &str,
        item: Option<&str>,
    ) -> [f32; 2] {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let element = document.element_handle(popup).unwrap();
        let element = item
            .map(|key| {
                document
                    .collection_item_handle(
                        element,
                        &UiSelectionKey::Text(key.into()),
                        "menu-command",
                    )
                    .unwrap()
            })
            .unwrap_or(element);
        let rect =
            acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    pub(crate) fn open(app: &mut App, entity: acacia_core::Entity, name: &str) {
        let point = point(app, entity, &format!("{name}-open"), None);
        click_at(app, point);
    }
}

pub(crate) mod viewport {
    use super::*;
    use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

    pub(crate) fn keys(app: &mut App, edges: &[(&str, bool)]) {
        keys_in(app, PRIMARY_WINDOW_ID, edges);
    }

    fn keys_in(app: &mut App, window: acacia_window::WindowId, edges: &[(&str, bool)]) {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for (key, pressed) in edges {
            frames.ingest(&WindowEvent {
                id: window,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{key}"),
                    pressed: *pressed,
                },
            });
        }
        run_until_idle(app);
    }
}
