//! The shell's test helpers the Animation panel's tests use.

use super::{App, PRIMARY_WINDOW_ID, SessionThread, UIDocumentStore, host_frame, run_until_idle};

pub(crate) fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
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
            acacia_ui_mount::set_presentation_text(world, document, source.element, value).unwrap();
            let world_ref = &*world;
            let mut queue = world_ref
                .resources()
                .borrow_mut::<acacia_events::EngineEventQueue>()
                .unwrap();
            queue.begin_frame();
            let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
            let value = stream.push_text(value).unwrap();
            assert!(stream.push_mounted(
                world_ref,
                document,
                entity,
                source.clone(),
                0,
                acacia_ui_api::UIEventKey::input(acacia_ui_api::UIPropertyId::TEXT),
                acacia_ui_api::UIActionModifiers::EMPTY,
                acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(
                    acacia_ui_api::UIValue::text(value)
                ))
            ));
        })
        .unwrap();
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(app);
}

pub(crate) fn submit_field(app: &mut App, entity: acacia_core::Entity, source: acacia_ui_mount::UIActionSource) {
    {
        let store = app.world.resources().borrow::<UIDocumentStore>().unwrap();
        let document = store.get(entity).unwrap();
        let mut queue = app
            .world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        queue.begin_frame();
        let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(stream.push_mounted(
            &app.world,
            document,
            entity,
            source,
            0,
            acacia_ui_api::UIEventId::Submit.at(acacia_ui_api::UIEventPhase::End),
            acacia_ui_api::UIActionModifiers::EMPTY,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Command(
                acacia_ui_api::UIActionCommand {
                    action: acacia_ui_api::UIActionId::from_name("submit"),
                    argument: acacia_ui_api::UIOptionValue::none()
                }
            ))
        ));
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(app);
}

pub(crate) mod asset_preview {
    use super::*;
    use acacia_editor_ui::dock::EditorDock;

    pub(crate) fn show(app: &mut App, old: &str, panel: &str) {
        let frame = app.world.resource_mut::<EditorDock>().frames.get_mut(&0).unwrap();
        let leaf = frame.leaves.iter_mut().find(|leaf| leaf.selected_panel == old).unwrap();
        leaf.selected_panel = panel.into();
        run_until_idle(app);
    }
}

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
    ) -> acacia_ui_api::UIElementId {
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
        let view = app
            .world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "inspector-fields")
            .unwrap();
        app.world
            .resource_mut::<acacia_ui_script::UIPresentationCommands>()
            .set_scroll_offset(view, [0.0, offset]);
        for _ in 0..8 {
            app.update();
        }
    }
}

pub(crate) mod hierarchy {
    use super::*;

    pub(crate) fn center(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UIElementId) -> [f32; 2] {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    }
}

pub(crate) mod hierarchy_rows {
    use super::*;

    pub(crate) fn type_text(app: &mut App, text: &str) {
        let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(text.into())),
        });
        app.update();
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        run_until_idle(app);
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

pub(crate) mod pickers {
    use super::*;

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

    fn click_element(app: &mut App, entity: acacia_core::Entity, element: acacia_ui_api::UIElementId) {
        let point = {
            let store = app.world.resource::<UIDocumentStore>();
            let document = store.get(entity).unwrap();
            let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
            [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
        };
        click_at(app, point);
    }

    pub(crate) fn is_open(app: &App, entity: acacia_core::Entity) -> bool {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        views.tree(document).is_open_popup(
            document
                .resolve(
                    &app.world,
                    document.element_handle(&app.world, "field-picker-popup").unwrap(),
                )
                .unwrap(),
        )
    }

    pub(crate) fn choose(app: &mut App, entity: acacia_core::Entity, key: &str) {
        let element = item(app, entity, "field-options", key, "field-option");
        click_element(app, entity, element);
    }

    pub(crate) fn filter(app: &mut App, entity: acacia_core::Entity, value: &str) {
        let source = {
            let store = app.world.resource::<UIDocumentStore>();
            let document = store.get(entity).unwrap();
            acacia_ui_mount::UIActionSource::new(
                &app.world,
                document,
                document
                    .resolve(
                        &app.world,
                        document.element_handle(&app.world, "picker-filter").unwrap(),
                    )
                    .unwrap(),
            )
        };
        type_field(app, entity, &source, value);
    }
}

pub(crate) mod transport {
    use acacia_editor::play::{PlayError, PlayModeBackend, PlayStepResult, PlayViewport};
    use acacia_node::NodeFile;

    /// A play backend that keeps the world it entered with and steps nothing.
    #[derive(Debug, Default)]
    pub(crate) struct Backend {
        world: Option<NodeFile>,
    }

    impl PlayModeBackend for Backend {
        fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
            Ok(())
        }

        fn enter(&mut self, world: &NodeFile, _project_root: &std::path::Path) -> Result<PlayStepResult, PlayError> {
            self.world = Some(world.clone());
            Ok(PlayStepResult::default())
        }

        fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
            Ok(PlayStepResult::default())
        }

        fn exit(&mut self) -> Result<(), PlayError> {
            self.world = None;
            Ok(())
        }

        fn snapshot(&self) -> Result<NodeFile, PlayError> {
            self.world.clone().ok_or(PlayError::NotActive)
        }

        fn is_active(&self) -> bool {
            self.world.is_some()
        }

        fn scripts_loaded(&self) -> bool {
            false
        }
    }
}

pub(crate) mod viewport {
    use super::*;
    use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

    pub(crate) fn keys(app: &mut App, edges: &[(&str, bool)]) {
        let frames = app.world.resource_mut::<WindowInputFrames>();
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
