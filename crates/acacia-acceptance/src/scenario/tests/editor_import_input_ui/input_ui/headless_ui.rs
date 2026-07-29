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

pub(super) struct HeadlessCanvas {
    world: World,
    entity: acacia_core::Entity,
}

impl HeadlessCanvas {
    pub(super) fn new(html: &str, width: u32, height: u32) -> Self {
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
            .expect("headless UI store must be installed")
            .insert(entity, state);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        Self { world, entity }
    }

    pub(super) fn node(&self, selector: &str) -> u32 {
        self.state()
            .dom
            .query_selector(selector)
            .unwrap_or_else(|| panic!("selector `{selector}` must resolve"))
    }

    pub(super) fn hit(&self, position: [f32; 2]) -> Option<u32> {
        hit_test_canvas_at(self.state(), position)
    }

    pub(super) fn click(&mut self, position: [f32; 2]) {
        self.pointer_frame(position, &["LeftButton"]);
        self.pointer_frame(position, &[]);
    }

    pub(super) fn type_text(&mut self, pointer_position: [f32; 2], text: &str) {
        {
            let input = self
                .world
                .get_resource_mut::<InputResource>()
                .expect("headless input resource must remain installed");
            input.drive_pointer(pointer_position, &[] as &[&str]);
            input.raw_state.keyboard.begin_frame();
            input.raw_state.keyboard.push_text(text);
        }
        ui_input_system(&mut self.world);
    }

    pub(super) fn focused_node(&self) -> Option<u32> {
        self.state().focused_node
    }

    pub(super) fn node_text(&self, node: u32) -> Option<&str> {
        self.state().dom.node(node).text_content.as_deref()
    }

    pub(super) fn click_recipients(&self) -> Vec<u32> {
        self.events()
            .iter()
            .filter(|event| event.event_type == UiEventType::Click)
            .map(|event| event.dom_index)
            .collect()
    }

    pub(super) fn clear_events(&mut self) {
        self.world
            .get_resource_mut::<UiEventQueue>()
            .expect("headless event queue must remain installed")
            .events
            .clear();
    }

    fn pointer_frame(&mut self, position: [f32; 2], buttons: &[&str]) {
        let input = self
            .world
            .get_resource_mut::<InputResource>()
            .expect("headless input resource must remain installed");
        input.drive_pointer(position, buttons);
        input.raw_state.keyboard.begin_frame();
        ui_input_system(&mut self.world);
    }

    fn state(&self) -> &UICanvasState {
        self.world
            .get_resource::<UiDocumentStore>()
            .expect("headless UI store must remain installed")
            .get(self.entity)
            .expect("headless canvas must remain mounted")
    }

    fn events(&self) -> &[UiEvent] {
        &self
            .world
            .get_resource::<UiEventQueue>()
            .expect("headless event queue must remain installed")
            .events
    }
}
