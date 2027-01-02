pub(crate) use acacia_app::App;
pub(crate) use acacia_editor_host::session_thread::SessionThread;
pub(crate) use acacia_ui_mount::UIDocumentStore;
pub(crate) use acacia_window::PRIMARY_WINDOW_ID;

use crate::{host_frame, run_until_idle};
#[cfg(feature = "editor-package-acacia-timeline")]
use acacia_core::Vector2;

pub(crate) fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, if pressed { &["LeftButton"] } else { &[] });
    host_frame(app);
}

#[cfg(feature = "editor-package-acacia-timeline")]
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
    source: &acacia_ui_mount::UIActionSource,
    value: &str,
) {
    UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, document| {
        acacia_ui_mount::set_presentation_text(world, document, source.node, value).unwrap();
    })
    .unwrap();
    let mut queue = app.world.resource_mut::<acacia_events::EngineEventQueue>();
    queue.begin_frame();
    let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
    assert!(stream.push(
        entity,
        source.clone(),
        acacia_core::WindowId::PRIMARY,
        acacia_ui_api::UIEventKey::input(acacia_ui_api::UIPropertyId::TEXT),
        acacia_ui_api::UIActionModifiers::NONE,
        acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(acacia_ui_api::UIValue::Text(
            value.to_owned()
        )))
    ));
    run_until_idle(app);
}

#[cfg(feature = "editor-package-acacia-timeline")]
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

#[cfg(feature = "editor-package-acacia-timeline")]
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
    ) -> acacia_core::Entity {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "inspector-fields").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(row.key.clone()),
                local,
            )
            .unwrap()
    }

    pub(crate) fn scroll(app: &mut App, entity: acacia_core::Entity, offset: f32) {
        acacia_ui_mount::engine::document_from_world(&mut app.world, entity)
            .get_element_by_id("inspector-fields")
            .unwrap()
            .set_scroll_offset(Vector2::new(0.0, offset))
            .unwrap();
        for _ in 0..8 {
            app.update();
        }
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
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

pub(crate) mod viewport {
    use super::*;
    use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

    pub(crate) fn keys(app: &mut App, edges: &[(&str, bool)]) {
        keys_in(app, PRIMARY_WINDOW_ID, edges);
    }

    fn keys_in(app: &mut App, window: acacia_core::WindowId, edges: &[(&str, bool)]) {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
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
