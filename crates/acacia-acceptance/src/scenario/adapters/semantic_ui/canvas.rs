use acacia_ecs::World;
use acacia_input::InputResource;
use acacia_ui::systems::{
    build_canvas_state_from_doc, hit_test_canvas_at, ui_input_system, ui_layout_system,
    ui_style_resolution_system, UICanvasBuildConfig,
};
use acacia_ui::{
    parse_ui_document, CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvasState,
    UiDocumentStore, UiEvent, UiEventQueue, UiEventType,
};
use acacia_window::{WindowState, PRIMARY_WINDOW_ID};

pub struct HeadlessCanvas {
    world: World,
    entity: acacia_core::Entity,
}

impl HeadlessCanvas {
    #[must_use]
    pub fn new(html: &str, width: u32, height: u32) -> Self {
        let document = parse_ui_document(html);
        let state = build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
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
        world.insert_resource(UiEventQueue::new());
        world.insert_resource(InputResource::new());
        let entity = world.spawn();
        world
            .get_resource_mut::<UiDocumentStore>()
            .expect("new headless UI world owns its document store")
            .insert(entity, state);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        Self { world, entity }
    }

    pub fn node(&self, selector: &str) -> Result<u32, String> {
        self.state()?
            .dom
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

    pub fn type_text(&mut self, pointer_position: [f32; 2], text: &str) -> Result<(), String> {
        {
            let input = self
                .world
                .get_resource_mut::<InputResource>()
                .ok_or_else(|| "headless UI input resource is absent".to_owned())?;
            input.drive_pointer(pointer_position, &[] as &[&str]);
            input.raw_state.keyboard.begin_frame();
            input.raw_state.keyboard.push_text(text);
        }
        ui_input_system(&mut self.world);
        Ok(())
    }

    pub fn focused_node(&self) -> Result<Option<u32>, String> {
        Ok(self.state()?.focused_node)
    }

    pub fn node_text(&self, node: u32) -> Result<Option<String>, String> {
        Ok(self
            .state()?
            .dom
            .node(node)
            .text_content
            .as_ref()
            .map(ToOwned::to_owned))
    }

    pub fn click_recipients(&self) -> Result<Vec<u32>, String> {
        Ok(self
            .events()?
            .iter()
            .filter(|event| event.event_type == UiEventType::Click)
            .map(|event| event.dom_index)
            .collect())
    }

    pub fn clear_events(&mut self) -> Result<(), String> {
        self.world
            .get_resource_mut::<UiEventQueue>()
            .ok_or_else(|| "headless UI event queue is absent".to_owned())?
            .events
            .clear();
        Ok(())
    }

    fn pointer_frame(&mut self, position: [f32; 2], buttons: &[&str]) -> Result<(), String> {
        let input = self
            .world
            .get_resource_mut::<InputResource>()
            .ok_or_else(|| "headless UI input resource is absent".to_owned())?;
        input.drive_pointer(position, buttons);
        input.raw_state.keyboard.begin_frame();
        ui_input_system(&mut self.world);
        Ok(())
    }

    fn state(&self) -> Result<acacia_ecs::Borrow<'_, UICanvasState>, String> {
        let store = self
            .world
            .get_resource::<UiDocumentStore>()
            .ok_or_else(|| "headless UI document store is absent".to_owned())?;
        acacia_ecs::Borrow::try_map(store, |store| store.get(self.entity))
            .map_err(|_| "headless UI canvas is not mounted".to_owned())
    }

    fn events(&self) -> Result<acacia_ecs::Borrow<'_, [UiEvent]>, String> {
        let events = self
            .world
            .get_resource::<UiEventQueue>()
            .ok_or_else(|| "headless UI event queue is absent".to_owned())?;
        Ok(acacia_ecs::Borrow::map(events, |events| {
            events.events.as_slice()
        }))
    }
}
