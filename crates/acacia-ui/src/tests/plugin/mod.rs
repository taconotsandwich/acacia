use super::*;
use acacia_app::FrameExecution;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_input::InputPlugin;
use acacia_loader::Handle;
use acacia_ui_api::{
    UIActionBatch, UIActionCommand, UIActionCursor, UIActionId, UIActionPayloadData, UIEventId, UIEventPhase,
    UIMessage, UIOptionValue,
};
use acacia_ui_mount::UIActionQueueExt;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use acacia_ui_core::CompiledUIDocument;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount};

mod commands;
mod render_only;

#[test]
fn plugin_installs_the_image_seam_paint_owns() {
    let mut app = App::new();
    app.add_plugin(UIPlugin);

    // Paint resolves catalog images and holds the dynamic sources; acacia-ui
    // only makes sure the seam exists before anything registers into it.
    assert!(app.world.get_resource::<UIImageResolvers>().is_some());
    assert!(app.world.get_resource::<UIDynamicImageSources>().is_some());
    assert!(app.world.get_resource::<UIElementImages>().is_some());
    let pumps = app
        .world
        .get_resource::<UIDynamicFramePumps>()
        .expect("the plugin installs the frame-pump registry");
    assert_eq!(
        pumps.len(),
        1,
        "only the pump of the images scripts hand elements is registered here"
    );
}

#[test]
fn plugin_with_overlay_target_targets_the_named_slot() {
    let mut app = App::new();
    app.add_resource(acacia_render::AcaciaRenderer::new());
    app.add_plugin(UIPlugin::with_overlay_target("custom_overlay"));

    assert!(app.world.get_resource::<UIFrameContext>().is_some());
    let pipeline = app.world.resource::<acacia_render::AcaciaRenderer>();
    let overlay = pipeline
        .feature_info()
        .into_iter()
        .find(|info| info.id == "acacia::ui_overlay")
        .expect("overlay plugin installs the UI overlay feature");
    assert_eq!(
        overlay.produces,
        vec![acacia_render::PipelineSlot::Color("custom_overlay".into())]
    );
}

// -----------------------------------------------------------------------
// Frame ordering: interactions are published in the frame that produced them.
// -----------------------------------------------------------------------

/// Records the semantic actions visible to an ordinary `Phase::Update` system,
/// one entry per frame.
#[derive(Default)]
struct UpdateActionProbe {
    frames: Vec<Vec<(UIEventId, UIEventPhase)>>,
}

impl Resource for UpdateActionProbe {}

const ACTION_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#hit { width: 40px; height: 20px; }
</style></head><body><div id="hit" command="--play"></div></body></html>"#;

fn loaded_ui_document(markup: &str) -> Handle<CompiledUIDocument> {
    let handle = Handle::<CompiledUIDocument>::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(acacia_ui_mount::test_support::document(markup)));
    handle
}

fn overlay_canvas(document: Handle<CompiledUIDocument>) -> UICanvas {
    UICanvas {
        document_id: document,
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: PRIMARY_WINDOW_ID,
        sort_layer: 1,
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
        clock: None,
    }
}

/// One overlay canvas driven by the real plugin schedule, with a gameplay
/// system in `Phase::Update` snapshotting the action arena each frame.
fn action_probe_app() -> (App, Entity) {
    action_probe_app_with_order(true)
}

fn action_probe_app_with_order(input_first: bool) -> (App, Entity) {
    let mut app = App::new();
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    app.add_resource(UpdateActionProbe::default());
    if input_first {
        app.add_plugin(InputPlugin);
        app.add_plugin(UIPlugin);
    } else {
        app.add_plugin(UIPlugin);
        app.add_plugin(InputPlugin);
    }
    app.add_exclusive_system(Phase::Update, |world: &mut World| {
        let kinds = world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .map(|record| record.event.what())
            .collect::<Vec<_>>();
        world.resource_mut::<UpdateActionProbe>().frames.push(kinds);
    });

    let canvas = app.world.spawn();
    app.world
        .add_component(canvas, overlay_canvas(loaded_ui_document(ACTION_DOC)));
    (app, canvas)
}

fn drive_pointer(app: &mut App, position: [f32; 2], buttons: &[&str]) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(acacia_window::PRIMARY_WINDOW_ID, position, buttons);
}

fn assert_action_probe_sequence(app: &mut App, canvas: Entity) {
    // Frame 1 mounts and lays the canvas out; no pointer has moved yet.
    app.run_frame(FrameExecution::UpdateOnly);
    assert!(
        app.world.resource::<UIDocumentStore>().get(canvas).is_some(),
        "the canvas should mount on its first frame"
    );

    // Frame 2 presses over the action element.
    drive_pointer(app, [10.0, 10.0], &["LeftButton"]);
    app.run_frame(FrameExecution::UpdateOnly);

    // Frame 3 releases it on the same element, producing the click.
    drive_pointer(app, [10.0, 10.0], &[] as &[&str]);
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
        vec![
            (UIEventId::Hover, UIEventPhase::Start),
            (UIEventId::Hover, UIEventPhase::Start),
            (UIEventId::Hover, UIEventPhase::Start),
            (UIEventId::Hover, UIEventPhase::Update),
            (UIEventId::Press, UIEventPhase::Start)
        ],
        "the press frame must publish enter on html, body and the element, \
         the motion that caused it, and down before gameplay Update"
    );
    assert_eq!(
        probe.frames[2],
        vec![
            (UIEventId::Press, UIEventPhase::End),
            (UIEventId::Click, UIEventPhase::End),
            (UIEventId::Command, UIEventPhase::End)
        ],
        "the release frame must publish up, click, and the authored command \
         before gameplay Update, without carrying the previous frame's actions"
    );
}

#[test]
fn input_publishes_actions_before_gameplay_update() {
    let (mut app, canvas) = action_probe_app();
    assert_action_probe_sequence(&mut app, canvas);
}

#[test]
fn ui_plugin_before_input_plugin_coordinates_input_and_actions_identically() {
    let (mut app, canvas) = action_probe_app_with_order(false);
    assert_action_probe_sequence(&mut app, canvas);
    let input = app.world.resource::<acacia_input::InputResource>();
    assert!(input.action_maps.maps.contains_key("UI"));
}

#[test]
fn actions_stay_readable_for_the_rest_of_the_producing_frame() {
    let (mut app, canvas) = action_probe_app();
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &["LeftButton"]);
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &[] as &[&str]);
    app.run_frame(FrameExecution::UpdateOnly);

    let hit = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("canvas should stay mounted")
        .dom()
        .query_selector("#hit")
        .expect("the action element should resolve");
    let stream = app.world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.ui_actions();
    let click = actions
        .iter()
        .find(|record| record.event.what() == (UIEventId::Click, UIEventPhase::End))
        .expect("the click must still be readable after the frame's Update");
    assert_eq!(click.canvas, canvas);
    assert_eq!(click.node, hit);
    let command = actions
        .iter()
        .find(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .expect("the authored command must publish its own command");
    assert_eq!(
        command.event.payload.data().expect("command payload decodes"),
        UIActionPayloadData::Command(UIActionCommand {
            action: UIActionId::from_name("--play"),
            argument: UIOptionValue::none(),
        }),
        "the command names the authored action, not a DOM position"
    );
}

/// The schedule derives semantics with everything else a frame settles, so a
/// platform client reading between frames never sees a stale tree.
#[test]
fn a_frame_leaves_every_canvas_semantics_current() {
    let (mut app, canvas) = action_probe_app();
    app.run_frame(FrameExecution::UpdateOnly);

    let store = app.world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas mounted");
    assert!(
        !state.semantics().is_empty(),
        "the frame derived what the document means"
    );
    assert!(
        !state.any_dirty(acacia_ui_layout::DirtyFlags::SEMANTICS_DIRTY),
        "the pass consumed the damage it derived from"
    );
}

/// An event published in one frame's `LateUpdate` is still readable from the
/// next frame's `Update` through a cursor.
#[test]
fn event_published_after_update_is_readable_from_the_next_frame() {
    let (mut app, canvas) = action_probe_app();
    app.run_frame(FrameExecution::UpdateOnly);

    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).expect("canvas mounted");
        let root = state.root();
        let source = acacia_ui_mount::UIActionSource::new(state, root);
        let mut queue = app
            .world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        let mut sink = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(sink.push(
            canvas,
            source,
            0,
            UIEventId::Reset.at(UIEventPhase::End),
            acacia_ui_api::UIActionModifiers::EMPTY,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::None),
        ));
    }
    let cursor = app.world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();
    let event_frame = app.world.resource::<acacia_events::EngineEventQueue>().frame();

    assert!(app.world.resource::<UpdateActionProbe>().frames[0].is_empty());

    app.run_frame(FrameExecution::UpdateOnly);
    let stream = app.world.resource::<acacia_events::EngineEventQueue>();
    assert!(
        stream.ui_frame() > event_frame,
        "a new frame is open by the second Update"
    );
    let bytes = stream
        .read_ui_actions(UIActionCursor::new(0), Some(canvas))
        .expect("a cursor inside the retained window reads");
    let message = UIMessage::parse(&bytes).expect("the batch is a well-formed message");
    let batch = message.root::<UIActionBatch>().expect("the root is an action batch");
    assert!(!batch.error.is_present(), "an in-window read reports no error");
    let events = message.list(batch.events).expect("the batch names its events");
    assert!(
        events
            .iter()
            .any(|event| event.what() == (UIEventId::Reset, UIEventPhase::End)),
        "the previous frame's event must still be readable, got {:?}",
        events.iter().map(|event| event.what()).collect::<Vec<_>>()
    );
    assert!(
        cursor <= batch.next_cursor.value(),
        "the batch advances the cursor past the event"
    );
}

#[test]
fn removing_a_canvas_removes_the_mount_that_placed_it() {
    let mut app = App::new();
    app.add_plugin(UIPlugin);
    let [host, child] = [(); 2].map(|()| {
        let canvas = app.world.spawn();
        app.world
            .add_component(canvas, overlay_canvas(loaded_ui_document(ACTION_DOC)));
        canvas
    });
    let mount = UICanvasMount {
        host,
        element: acacia_ui_api::UIElementId::new(1, 1),
    };
    app.world.add_component(child, mount);

    assert!(app.world.remove_component::<UICanvas>(child));
    assert!(
        app.world.get_component::<UICanvasMount>(child).is_none(),
        "a mount places a canvas, so it goes with it"
    );

    app.world
        .add_component(child, overlay_canvas(loaded_ui_document(ACTION_DOC)));
    app.world.add_component(child, mount);
    assert!(app.world.remove_component::<UICanvasMount>(child));
    assert!(
        app.world.get_component::<UICanvas>(child).is_some(),
        "a canvas that is no longer mounted is drawn on its own window"
    );
}
