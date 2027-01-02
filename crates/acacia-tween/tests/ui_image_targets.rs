#![cfg(all(feature = "ui", feature = "test-fixtures"))]

use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::sync::Arc;
use std::time::Duration;

use acacia_app::{App, SortLayer, SortOrder, Time};
use acacia_core::{AssetId, ClockId, Entity, Vector2};
use acacia_loader::Handle;
use acacia_tween::TweenPlugin;
use acacia_ui::UIPlugin;
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIDocumentStore};
use acacia_ui_style::{BackgroundPositionAxis as Axis, LengthPercentage as Length};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

struct ImageMotionHarness {
    app: App,
    canvas: Entity,
}

impl ImageMotionHarness {
    fn new(html: &str) -> Self {
        let mut app = App::new();
        app.add_resource(acacia_app::engine::TimeState::new().into_time());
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
            UICanvas::default()
                .with_document_id_handle(Handle::new(AssetId::new()))
                .with_mode(RenderMode::ScreenSpaceOverlay)
                .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
                .with_target_window(PRIMARY_WINDOW_ID)
                .with_sort_layer(SortLayer::new(1))
                .with_sort_order(SortOrder::new(0))
                .with_reference_resolution(Vector2::new(800.0, 600.0))
                .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
                .with_match_width_or_height(0.5)
                .with_pixels_per_unit(100.0)
                .with_world_size(Vector2::new(8.0, 6.0))
                .with_depth_test(false)
                .with_face_camera(false),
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
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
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

    fn node(&self, selector: &str) -> Entity {
        let store = self.app.world.resource::<UIDocumentStore>();
        let state = store.get(self.canvas).unwrap();
        state.query_selector(&self.app.world, selector).unwrap()
    }

    fn set_class(&mut self, selector: &str, class: &str, present: bool) {
        let node = self.node(selector);
        UIDocumentStore::with_instance_mut(&mut self.app.world, self.canvas, |world, state| {
            state.write_class_slot(world, node, class, present);
        })
        .unwrap();
    }

    fn step(&mut self, dt_secs: f32) {
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
            .advance_before_schedule(Duration::from_secs_f64(f64::from(dt_secs)));
        self.app.update();
    }

    fn object_position(&self, selector: &str) -> (Axis, Axis) {
        let node = self.node(selector);
        let store = self.app.world.resource::<UIDocumentStore>();
        let pos = store
            .get(self.canvas)
            .unwrap()
            .style(&self.app.world, node)
            .object_position;
        (pos.x, pos.y)
    }

    fn background_position(&self, selector: &str) -> (Axis, Axis) {
        let node = self.node(selector);
        let store = self.app.world.resource::<UIDocumentStore>();
        let pos = store
            .get(self.canvas)
            .unwrap()
            .style(&self.app.world, node)
            .background_position[0];
        (pos.x, pos.y)
    }
}

#[test]
fn css_transitions_interpolate_image_and_background_positions_and_restore_percentages() {
    let mut h = ImageMotionHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #panel {
            width: 100px;
            height: 40px;
            background-image: url(test/tween-wide);
            background-size: 40px 10px;
            background-position: 0% 50%;
            transition: background-position 1s linear;
        }
        #panel.shifted {
            background-position: 100% 0%;
        }
        #image {
            width: 100px;
            height: 60px;
            object-fit: contain;
            object-position: 50% 50%;
            transition: object-position 1s linear;
        }
        #image.shifted {
            object-position: 100% 0%;
        }
        </style></head><body>
            <div id="panel"></div>
            <img id="image" src="test/tween-wide" />
        </body></html>"#,
    );

    assert_eq!(
        h.object_position("#image"),
        (Axis::Offset(Length::Percent(50.0)), Axis::Offset(Length::Percent(50.0)))
    );
    assert_eq!(
        h.background_position("#panel"),
        (Axis::Offset(Length::Percent(0.0)), Axis::Offset(Length::Percent(50.0)))
    );

    h.set_class("#image", "shifted", true);
    h.set_class("#panel", "shifted", true);
    h.step(0.0);
    h.step(0.5);

    assert_eq!(
        h.object_position("#image"),
        (Axis::Offset(Length::Percent(75.0)), Axis::Offset(Length::Percent(25.0)))
    );
    assert_eq!(
        h.background_position("#panel"),
        (Axis::Offset(Length::Percent(50.0)), Axis::Offset(Length::Percent(25.0)))
    );

    h.step(0.5);
    assert_eq!(
        h.object_position("#image"),
        (Axis::Offset(Length::Percent(100.0)), Axis::Offset(Length::Percent(0.0)))
    );
    assert_eq!(
        h.background_position("#panel"),
        (Axis::Offset(Length::Percent(100.0)), Axis::Offset(Length::Percent(0.0)))
    );

    // Removing the class transitions cleanly back to the authored percentage positions.
    h.set_class("#image", "shifted", false);
    h.set_class("#panel", "shifted", false);
    h.step(0.0);
    h.step(1.0);
    assert_eq!(
        h.object_position("#image"),
        (Axis::Offset(Length::Percent(50.0)), Axis::Offset(Length::Percent(50.0)))
    );
    assert_eq!(
        h.background_position("#panel"),
        (Axis::Offset(Length::Percent(0.0)), Axis::Offset(Length::Percent(50.0)))
    );
}

#[test]
fn css_keyframes_pan_image_position_and_restore_authored_percentage_units() {
    let mut h = ImageMotionHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        @keyframes pan {
            from { object-position: 0% 50%; }
            to { object-position: 100% 50%; }
        }
        #image {
            width: 100px;
            height: 60px;
            object-fit: contain;
            object-position: 50% 50%;
        }
        #image.panning {
            animation: pan 1s linear;
        }
        </style></head><body>
            <img id="image" src="test/tween-wide" />
        </body></html>"#,
    );

    h.set_class("#image", "panning", true);
    h.step(0.0);
    assert_eq!(
        h.object_position("#image"),
        (Axis::Offset(Length::Percent(0.0)), Axis::Offset(Length::Percent(50.0)))
    );

    h.step(0.5);
    assert_eq!(
        h.object_position("#image"),
        (Axis::Offset(Length::Percent(50.0)), Axis::Offset(Length::Percent(50.0)))
    );

    // After the non-filling animation finishes, authored percentage units are restored.
    h.step(0.5);
    assert_eq!(
        h.object_position("#image"),
        (Axis::Offset(Length::Percent(50.0)), Axis::Offset(Length::Percent(50.0)))
    );
}
