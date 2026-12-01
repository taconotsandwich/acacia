use acacia_ecs::World;
use acacia_ui_compiler::{assemble_authoring_manifest, compile_ui_document};
use acacia_window::{PRIMARY_WINDOW_ID, WindowEvent, WindowEventKind, WindowInputFrames, WindowState, WindowTextEvent};
use {
    acacia_ui_api::{UiEventId, UiEventPhase},
    acacia_ui_core::CompiledUiDocument,
    acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, MountedUiInstance, RenderMode, UiActionQueueExt, UiActionRecord,
        UiDocumentStore,
    },
};
use {
    acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::hit_test::hit_test_canvas_at, acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
};

/// Compile a scenario's authored markup the way an import does, then project
/// it into the document a canvas mounts.
fn compile_scenario_document(html: &str) -> CompiledUiDocument {
    let manifest = assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    compile_ui_document("scenario.html", html, &manifest)
        .unwrap_or_else(|errors| panic!("scenario markup must compile:\n{errors}"))
}

pub struct HeadlessCanvas {
    world: World,
    entity: acacia_core::Entity,
    /// Where this reviewer last read to. The action stream never drains, so a
    /// scenario that wants a fresh slate moves its cursor rather than deleting
    /// what other readers have not seen.
    cursor: u64,
}

impl HeadlessCanvas {
    #[must_use]
    pub fn new(html: &str, width: u32, height: u32) -> Self {
        let document = compile_scenario_document(html);
        let state = build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: 1,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [width as f32, height as f32],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        );
        let mut world = World::new();
        world.insert_resource(WindowState {
            width,
            height,
            scale_factor: 1.0,
            ..WindowState::default()
        });
        world.insert_resource(UiDocumentStore::new());
        world.insert_resource(acacia_events::EngineEventQueue::new());
        world.insert_resource(WindowInputFrames::default());
        let entity = world.spawn();
        world
            .get_resource_mut::<UiDocumentStore>()
            .expect("new headless UI world owns its document store")
            .insert(entity, state);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        Self {
            world,
            entity,
            cursor: 0,
        }
    }

    pub fn node(&self, selector: &str) -> Result<u32, String> {
        self.state()?
            .dom()
            .query_selector(selector)
            .ok_or_else(|| format!("reviewed selector `{selector}` did not resolve"))
    }

    pub fn hit(&self, position: [f32; 2]) -> Result<Option<u32>, String> {
        let state = self.state()?;
        Ok(hit_test_canvas_at(&state, position))
    }

    pub fn click(&mut self, position: [f32; 2]) -> Result<(), String> {
        self.pointer_frame(position, &["LeftButton"])?;
        self.pointer_frame(position, &[])
    }

    /// Commit `text` to the window in the same frame as a pointer report, the
    /// way a window backend reports typed text.
    pub fn type_text(&mut self, pointer_position: [f32; 2], text: &str) -> Result<(), String> {
        self.drive_pointer(pointer_position, &[])?;
        self.world
            .get_resource_mut::<WindowInputFrames>()
            .ok_or_else(|| "headless UI window frames are absent".to_owned())?
            .ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::Text(WindowTextEvent::Committed(text.to_owned())),
            });
        acacia_window::sync_window_input_feed(&mut self.world);
        acacia_input::sync_world_ui_input_port(&mut self.world);
        acacia_ui_input::ui_input_system(&mut self.world);
        acacia_input::sync_world_ui_context_and_cursor(&mut self.world);
        acacia_window::sync_input_cursor_commands(&mut self.world);
        Ok(())
    }

    pub fn focused_node(&self) -> Result<Option<u32>, String> {
        Ok(self.state()?.focused_node)
    }

    pub fn node_text(&self, node: u32) -> Result<Option<String>, String> {
        Ok(self.state()?.direct_text_content(node))
    }

    pub fn click_recipients(&self) -> Result<Vec<u32>, String> {
        let cursor = self.cursor;
        Ok(self
            .actions()?
            .iter()
            .filter(|record| {
                record.event.sequence >= cursor && record.event.what() == (UiEventId::Click, UiEventPhase::End)
            })
            .map(|record| record.node)
            .collect())
    }

    pub fn clear_events(&mut self) -> Result<(), String> {
        self.cursor = self
            .world
            .get_resource::<acacia_events::EngineEventQueue>()
            .ok_or_else(|| "headless UI action stream is absent".to_owned())?
            .ui_next_cursor();
        Ok(())
    }

    fn pointer_frame(&mut self, position: [f32; 2], buttons: &[&str]) -> Result<(), String> {
        self.drive_pointer(position, buttons)?;
        acacia_window::sync_window_input_feed(&mut self.world);
        acacia_input::sync_world_ui_input_port(&mut self.world);
        acacia_ui_input::ui_input_system(&mut self.world);
        acacia_input::sync_world_ui_context_and_cursor(&mut self.world);
        acacia_window::sync_input_cursor_commands(&mut self.world);
        Ok(())
    }

    /// Report a pointer the way a window backend does, so a reviewed scenario
    /// exercises the same routing path a running host takes.
    fn drive_pointer(&mut self, position: [f32; 2], buttons: &[&str]) -> Result<(), String> {
        let frames = self
            .world
            .get_resource_mut::<WindowInputFrames>()
            .ok_or_else(|| "headless UI window frames are absent".to_owned())?;
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
        Ok(())
    }

    fn state(&self) -> Result<acacia_ecs::Borrow<'_, MountedUiInstance>, String> {
        let store = self
            .world
            .get_resource::<UiDocumentStore>()
            .ok_or_else(|| "headless UI document store is absent".to_owned())?;
        acacia_ecs::Borrow::try_map(store, |store| store.get(self.entity))
            .map_err(|_| "headless UI canvas is not mounted".to_owned())
    }

    fn actions(&self) -> Result<Vec<UiActionRecord>, String> {
        let stream = self
            .world
            .get_resource::<acacia_events::EngineEventQueue>()
            .ok_or_else(|| "headless UI action stream is absent".to_owned())?;
        Ok(stream.ui_actions())
    }
}
