mod animations;
mod events_and_layers;
mod transitions;

use std::sync::Arc;
use std::time::Duration;

use acacia_app::{App, FrameDemand, FrameExecution, FrameRenderMode, FrameUpdateMode, Time};
use acacia_core::{AssetId, ClockId, Color, Entity};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_tween::TweenPlugin;
use acacia_ui::UIPlugin;
use acacia_ui_api::{UIActionId, UIElementId, UIEventId, UIEventPhase, UIPropertyId};
use acacia_ui_core::CompiledUIDocument;
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UIActionQueueExt, UICanvas, UIDocumentStore, UIWorldViews,
    systems::UIMediaPreferences,
};
use acacia_ui_style::LengthPercentageAuto as Auto;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

pub(super) fn prop(name: &str) -> UIPropertyId {
    acacia_ui_style::longhand_id(name).expect("canonical UI longhand")
}

pub(super) const PAINT_DIRTY_BIT: u8 = 0x04;

pub(super) fn opacity_id() -> UIPropertyId {
    prop("opacity")
}

pub(super) struct UIAppHarness {
    pub(super) app: App,
    pub(super) canvas: Entity,
}

impl UIAppHarness {
    pub(super) fn new(html: &str) -> Self {
        let mut app = App::new();
        app.add_resource(Time::new());
        app.add_resource(WindowState {
            width: 800,
            height: 600,
            scale_factor: 1.0,
            ..Default::default()
        });
        app.add_plugin(UIPlugin);
        app.add_plugin(TweenPlugin::default());

        let doc = acacia_ui_mount::test_support::compile(html);
        let canvas = app.world.spawn();
        app.world.add_component(
            canvas,
            UICanvas {
                document_id: Handle::new(AssetId::new()),
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: 1,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [800.0, 600.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [8.0, 6.0],
                depth_test: false,
                face_camera: false,
                clock: None,
            },
        );
        let state = acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_shared(
            &mut app.world,
            canvas,
            Arc::new(doc),
            None,
            acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: 1,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [800.0, 600.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [8.0, 6.0],
                depth_test: false,
                face_camera: false,
                clock: ClockId::REAL,
            },
        );
        app.world.resource_mut::<UIDocumentStore>().insert(canvas, state);
        app.update();
        Self { app, canvas }
    }

    pub(super) fn world(&self) -> &World {
        &self.app.world
    }

    pub(super) fn world_mut(&mut self) -> &mut World {
        &mut self.app.world
    }

    pub(super) fn node(&self, selector: &str) -> Entity {
        let store = self.app.world.resource::<UIDocumentStore>();
        let state = store.get(self.canvas).unwrap();
        state.query_selector(&self.app.world, selector).unwrap()
    }

    pub(super) fn element(&self, selector: &str) -> UIElementId {
        let store = self.app.world.resource::<UIDocumentStore>();
        let state = store.get(self.canvas).unwrap();
        state.identify(state.query_selector(&self.app.world, selector).unwrap())
    }

    pub(super) fn set_class(&mut self, selector: &str, class: &str, present: bool) {
        let node = self.node(selector);
        UIDocumentStore::with_instance_mut(&mut self.app.world, self.canvas, |world, state| {
            state.write_class_slot(world, node, class, present);
        })
        .unwrap();
    }

    pub(super) fn step(&mut self, dt_secs: f32) -> Vec<(Entity, UIEventId, UIEventPhase, u32)> {
        self.app
            .world
            .resource_mut::<Time>()
            .advance_before_schedule(Duration::from_secs_f64(f64::from(dt_secs)));
        self.app.update();
        self.motion_actions()
    }

    pub(super) fn step_update_only(&mut self, dt_secs: f32) -> Vec<(Entity, UIEventId, UIEventPhase, u32)> {
        self.app
            .world
            .resource_mut::<Time>()
            .advance_before_schedule(Duration::from_secs_f64(f64::from(dt_secs)));
        self.app.run_frame(FrameExecution::UpdateOnly);
        self.motion_actions()
    }

    pub(super) fn motion_actions(&self) -> Vec<(Entity, UIEventId, UIEventPhase, u32)> {
        self.app
            .world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .filter(|record| matches!(record.event.event, UIEventId::Transition | UIEventId::Animation))
            .map(|record| {
                (
                    record.node,
                    record.event.event,
                    record.event.phase,
                    record.event.subject,
                )
            })
            .collect()
    }

    pub(super) fn opacity(&self, selector: &str) -> f32 {
        let node = self.node(selector);
        self.app
            .world
            .resource::<UIDocumentStore>()
            .get(self.canvas)
            .unwrap()
            .style(&self.app.world, node)
            .opacity
    }

    pub(super) fn compositor_opacity(&self, selector: &str) -> Option<f32> {
        let node = self.node(selector);
        self.app
            .world
            .get::<acacia_ui_mount::UIComputedStyle>(node)
            .and_then(|style| style.compositor_opacity)
    }

    pub(super) fn width_px(&self, selector: &str) -> f32 {
        let node = self.node(selector);
        match self
            .app
            .world
            .resource::<UIDocumentStore>()
            .get(self.canvas)
            .unwrap()
            .style(&self.app.world, node)
            .width
        {
            Auto::Px(v) => v,
            other => panic!("expected px width, got {other:?}"),
        }
    }

    pub(super) fn bg(&self, selector: &str) -> Color {
        let node = self.node(selector);
        self.app
            .world
            .resource::<UIDocumentStore>()
            .get(self.canvas)
            .unwrap()
            .style(&self.app.world, node)
            .background_color
    }

    pub(super) fn dirty_bits(&self, selector: &str) -> u8 {
        let node = self.node(selector);
        let store = self.app.world.resource::<UIDocumentStore>();
        UIWorldViews::new(&self.app.world)
            .tree(store.get(self.canvas).unwrap())
            .dirty(node)
            .bits()
    }

    pub(super) fn clear_dirty(&mut self, selector: &str) {
        let node = self.node(selector);
        UIDocumentStore::with_instance_mut(&mut self.app.world, self.canvas, |world, state| {
            let current = UIWorldViews::new(world).tree(state).dirty(node);
            state.clear_dirty(world, node, current);
        })
        .unwrap();
    }

    pub(super) fn set_reduced_motion(&mut self, reduced: bool) {
        self.app.world.insert_resource(UIMediaPreferences {
            reduced_motion: reduced,
            ..Default::default()
        });
    }
}

#[track_caller]
pub(super) fn assert_close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-4, "expected {expected}, got {actual}");
}
