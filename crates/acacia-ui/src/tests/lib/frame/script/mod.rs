// -----------------------------------------------------------------------
// The script-facing presentation surface
//
// Every test here drives a real world through the three passes the plugin
// schedules: actions publish in the early half of the frame, the commands a
// script wrote apply before style and layout, and the snapshot publishes once
// the frame has settled. Nothing reaches inside a mounted instance to arrange
// an outcome -- a test says what a script would say, runs the frame, and reads
// the snapshot back.
// -----------------------------------------------------------------------

use acacia_ui_api::{
    UiBindingId, UiBindingUpdate, UiCollectionKey, UiCommandError, UiCommandId, UiCommandResultValueData, UiElementId,
    UiFocusDirection, UiLengthPercentage, UiPosition2, UiPropertyValue, UiPropertyValueData, UiValue, UiValueData,
};
use acacia_ui_text::{FontSystem, GlyphAtlas};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_mount::UiActionQueueExt;
use acacia_ui_mount::mounted::UiDocumentStore;
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode};
use acacia_ui_script::test_support::*;
use acacia_ui_script::*;
use {
    acacia_ui_input::test_support::step_ui_input, acacia_ui_input::ui_event_dispatch_system,
    acacia_ui_mount::systems::UiFrameContext, acacia_ui_mount::systems::canvas_sync::UiCanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::layout::ui_layout_system, acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system, acacia_ui_mount::systems::ui_frame_context_system,
    acacia_ui_mount::systems::ui_selection_actions_flush_system,
};

include!("commands.rs");
include!("scroll.rs");
include!("geometry.rs");
include!("snapshot.rs");
include!("actions.rs");
include!("popups.rs");
include!("radio_progress.rs");
include!("collections.rs");
include!("select.rs");
include!("tree.rs");
include!("draw.rs");
include!("parity.rs");
include!("keyed.rs");
include!("frame_demand.rs");
include!("proxy.rs");
include!("visibility.rs");
include!("properties.rs");
include!("text_selection.rs");
include!("query.rs");
include!("prevent_default.rs");

/// One canvas mounting `html` in a world wired the way the plugin wires one:
/// the presentation resources present, the action event registered, and one
/// frame already run so layout has settled.
fn world(html: &str) -> (World, Entity) {
    let (mut world, entity) = bare_world(html, 0);
    frame(&mut world);
    (world, entity)
}

/// A world holding one canvas at `sort_order`, before any frame has run.
fn bare_world(html: &str, sort_order: i16) -> (World, Entity) {
    let document = acacia_ui_mount::test_support::document(html);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        UiCanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );

    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(acacia_input::InputResource::new());
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UiPresentationCommands::new());
    world.insert_resource(UiPresentationSnapshot::new());
    world.insert_resource(UiScriptActionCursor::new());
    world.insert_resource(UiScriptCommandResults::default());
    world.register_event::<UiActionEvent>();

    let entity = world.spawn();
    world.resource_mut::<UiDocumentStore>().insert(entity, state);
    (world, entity)
}

/// Mount a second canvas on the same window, above or below the first
/// depending on `sort_order`.
fn add_canvas(world: &mut World, html: &str, sort_order: i16) -> Entity {
    let document = acacia_ui_mount::test_support::document(html);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        UiCanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    let entity = world.spawn();
    world.resource_mut::<UiDocumentStore>().insert(entity, state);
    entity
}

/// Run one frame in the order the plugin schedules it.
///
/// The event swap at the top is the frame boundary the scheduler crosses; the
/// rest is the UI's own sequence, with the point a script's `Update` runs
/// marked between the pass that publishes actions and the pass that reads the
/// command queue.
fn frame(world: &mut World) {
    frame_with(world, |_| {});
}

/// [`frame`], running `script` where a script's `Update` runs: after the
/// frame's actions are published and before the commands it writes apply.
fn frame_with(world: &mut World, script: impl FnOnce(&mut World)) {
    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(world);
    ui_frame_context_system(world);
    step_ui_input(world);
    ui_script_action_publish_system(world);
    // A script's `Update` runs here: it reads the actions just published and
    // writes into the queue the next pass takes.
    script(world);
    ui_script_command_system(world);
    ui_event_dispatch_system(world);
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    acacia_ui_mount::systems::popup::ui_popup_placement_system(world);
    acacia_ui_mount::systems::semantics::ui_semantics_system(world);
    ui_script_snapshot_system(world);
}

/// Write into the command queue the way a script's `Update` writes into it.
fn queue<T>(world: &mut World, write: impl FnOnce(&mut UiPresentationCommands) -> T) -> T {
    write(world.resource_mut::<UiPresentationCommands>())
}

/// The identity of the element an authored id names on `canvas`.
fn element(world: &World, canvas: Entity, authored_id: &str) -> UiElementId {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .element_handle(authored_id)
        .expect("the test document authors this id")
}

/// The snapshot the last frame published.
fn snapshot(world: &World) -> acacia_ecs::Borrow<'_, UiPresentationSnapshot> {
    world.resource::<UiPresentationSnapshot>()
}

/// What the frame published for one command.
fn outcome(world: &World, command: UiCommandId) -> (Option<UiCommandError>, UiCommandResultValueData) {
    let published = snapshot(world);
    let result = published
        .result(command)
        .unwrap_or_else(|| panic!("every queued command is answered; {command:?} was not"));
    (
        result.error.get(),
        result.value.data().expect("a published result decodes"),
    )
}

/// The value one served command produced.
fn served(world: &World, command: UiCommandId) -> UiCommandResultValueData {
    let (error, value) = outcome(world, command);
    assert_eq!(error, None, "the command was refused");
    value
}

/// Why one command was refused.
fn refused(world: &World, command: UiCommandId) -> UiCommandError {
    let (error, value) = outcome(world, command);
    assert_eq!(
        value,
        UiCommandResultValueData::None,
        "a refused command carries no value"
    );
    error.expect("the command was served")
}

/// The decoded runtime value a served command produced. A property read
/// answers with a property value, which says the same thing as a scalar.
fn served_value(world: &World, command: UiCommandId) -> UiValueData {
    let value = match served(world, command) {
        UiCommandResultValueData::Value(value) => value,
        UiCommandResultValueData::Property(value) => value.to_value().expect("the property value is a scalar"),
        other => panic!("expected a value, got {other:?}"),
    };
    value.data().expect("a value decodes")
}

/// The text a served result carries, read out of the snapshot's own arena.
fn served_text(world: &World, command: UiCommandId) -> String {
    let published = snapshot(world);
    match served_value(world, command) {
        UiValueData::Text(text) => arena_str(published.arena(), text)
            .expect("published text names the snapshot's own arena")
            .to_owned(),
        other => panic!("expected text, got {other:?}"),
    }
}

/// Whether a served boolean result is true.
fn served_bool(world: &World, command: UiCommandId) -> bool {
    match served(world, command) {
        UiCommandResultValueData::Boolean(value) => bool::from(value),
        UiCommandResultValueData::Property(value) => match value.data() {
            Ok(UiPropertyValueData::Boolean(value)) => bool::from(value),
            other => panic!("expected a boolean, got {other:?}"),
        },
        other => panic!("expected a boolean, got {other:?}"),
    }
}
