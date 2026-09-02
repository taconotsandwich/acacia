use super::*;
use acacia_app::FrameExecution;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_input::InputResource;
use acacia_loader::Handle;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_ui_api::UiActionKind;
use acacia_window::{WindowState, PRIMARY_WINDOW_ID};

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use crate::document::UIDocument;

struct TestFeature {
    id: &'static str,
}

impl RenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

#[test]
fn ldr_overlay_inserts_before_composite() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::tonemap",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::composite",
    }));

    insert_ui_overlay_feature(&mut pipeline, "ldr");

    let ids = pipeline
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec!["acacia::tonemap", "acacia::ui_overlay", "acacia::composite"]
    );
}

#[test]
fn graph_output_overlay_inserts_after_composite() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::render2d",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::composite",
    }));

    insert_ui_overlay_feature(&mut pipeline, acacia_render::FRAME_TARGET_GRAPH_OUTPUT);

    let ids = pipeline
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
}

// -----------------------------------------------------------------------
// Frame ordering: interactions are published in the frame that produced them.
// -----------------------------------------------------------------------

/// Records the semantic actions visible to an ordinary `Phase::Update` system,
/// one entry per frame.
#[derive(Default)]
struct UpdateActionProbe {
    frames: Vec<Vec<UiActionKind>>,
}

impl Resource for UpdateActionProbe {}

const ACTION_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#hit { width: 40px; height: 20px; }
</style></head><body><div id="hit" data-action="play"></div></body></html>"#;

fn loaded_ui_document(markup: &str) -> Handle<UIDocument> {
    let handle = Handle::<UIDocument>::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(crate::parse_ui_document(markup)));
    handle
}

fn overlay_canvas(document: Handle<UIDocument>) -> UICanvas {
    UICanvas {
        document,
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [200.0, 200.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
    }
}

/// One overlay canvas driven by the real plugin schedule, with a gameplay
/// system in `Phase::Update` snapshotting the action arena each frame.
fn action_probe_app() -> (App, Entity) {
    let mut app = App::new();
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    app.add_resource(InputResource::new());
    app.add_resource(UpdateActionProbe::default());
    app.add_plugin(UiPlugin);
    app.add_exclusive_system(Phase::Update, |world: &mut World| {
        let kinds = world
            .resource::<UiEventQueue>()
            .events
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>();
        world.resource_mut::<UpdateActionProbe>().frames.push(kinds);
    });

    let canvas = app.world.spawn();
    app.world
        .add_component(canvas, overlay_canvas(loaded_ui_document(ACTION_DOC)));
    (app, canvas)
}

fn drive_pointer(app: &mut App, position: [f32; 2], buttons: &[&str]) {
    app.world
        .resource_mut::<InputResource>()
        .drive_pointer(position, buttons);
}

#[test]
fn input_publishes_actions_before_gameplay_update() {
    let (mut app, canvas) = action_probe_app();

    // Frame 1 mounts and lays the canvas out; no pointer has moved yet.
    app.run_frame(FrameExecution::UpdateOnly);
    assert!(
        app.world
            .resource::<UiDocumentStore>()
            .get(canvas)
            .is_some(),
        "the canvas should mount on its first frame"
    );

    // Frame 2 presses over the action element.
    drive_pointer(&mut app, [10.0, 10.0], &["Left"]);
    app.run_frame(FrameExecution::UpdateOnly);

    // Frame 3 releases it on the same element, producing the click.
    drive_pointer(&mut app, [10.0, 10.0], &[] as &[&str]);
    app.run_frame(FrameExecution::UpdateOnly);

    let probe = app.world.resource::<UpdateActionProbe>();
    assert_eq!(probe.frames.len(), 3, "one probe entry per frame");
    assert!(
        probe.frames[0].is_empty(),
        "the arena starts each frame empty, got {:?}",
        probe.frames[0]
    );
    assert_eq!(
        probe.frames[1],
        vec![UiActionKind::PointerEnter, UiActionKind::PointerDown],
        "the press frame must publish enter and down before gameplay Update"
    );
    assert_eq!(
        probe.frames[2],
        vec![UiActionKind::PointerUp, UiActionKind::Click],
        "the release frame must publish up and click before gameplay Update, \
         without carrying the previous frame's actions"
    );
}

#[test]
fn actions_stay_readable_for_the_rest_of_the_producing_frame() {
    let (mut app, canvas) = action_probe_app();
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &["Left"]);
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &[] as &[&str]);
    app.run_frame(FrameExecution::UpdateOnly);

    let hit = app
        .world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("canvas should stay mounted")
        .dom
        .query_selector("#hit")
        .expect("the action element should resolve");
    let queue = app.world.resource::<UiEventQueue>();
    let click = queue
        .events
        .iter()
        .find(|event| event.kind == UiActionKind::Click)
        .expect("the click must still be readable after the frame's Update");
    assert_eq!(click.canvas, canvas);
    assert_eq!(click.dom_index, hit);
}
