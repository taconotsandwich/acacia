// -----------------------------------------------------------------------
// The script-facing DOM surface
//
// Every test here drives a real world through the passes the plugin schedules:
// actions publish in the early half of the frame, scripts read and write the
// mounted DOM directly through `Document` / `Element`, and style, layout,
// shaping, popups, and semantics settle in the same frame.
// -----------------------------------------------------------------------

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::{FontSystem, GlyphAtlas};
use acacia_ui_api::presentation::{
    UIBindingWrite, UICollectionChange, UICollectionField, UICollectionKey, UICollectionRecord, UIValue,
};
use acacia_ui_api::{
    UIBindingId, UICollectionId, UICommandError, UIEvent, UIFocusDirection, UIPointerButton, UIPointerButtons,
    UIPointerFacts, UIPointerId, UIPointerType, UIUnitScalar,
};
use acacia_ui_input::test_support::step_ui_input;
use acacia_ui_input::ui_event_dispatch_system;
use acacia_ui_mount::engine::{
    document_from_world, document_generation, document_window, element_focus_within, element_is_shown,
    element_layout_rect, element_number, element_scroll_extent, request_frame_after, set_element_number, show_modal_at,
    show_popover_at,
};
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::systems::UIFrameContext;
use acacia_ui_mount::systems::canvas_sync::{UICanvasBuildConfig, build_canvas_state_from_doc};
use acacia_ui_mount::systems::layout::ui_layout_system;
use acacia_ui_mount::systems::style::ui_style_resolution_system;
use acacia_ui_mount::systems::text::ui_text_shaping_system;
use acacia_ui_mount::systems::ui_frame_context_system;
use acacia_ui_mount::systems::ui_selection_actions_flush_system;
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UIActionQueueExt, UIWorldViews};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use glam::Vec2;

const WINDOW: u64 = PRIMARY_WINDOW_ID.0;

fn facts() -> UIPointerFacts {
    UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::EMPTY,
        window_x: 1.0,
        window_y: 2.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UIUnitScalar::ZERO,
        click_count: 1,
    }
}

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
include!("visibility.rs");
include!("properties.rs");
include!("text_selection.rs");
include!("query.rs");
include!("prevent_default.rs");

mod proxy {
    use super::{
        Entity, UICommandError, UIDocumentStore, World, add_canvas, element, frame, push_click, push_text, world,
    };
    use acacia_events::{entity_to_u64, u64_to_entity};
    use acacia_ui_api::{UICommandId, UICommandResultValueData};
    use acacia_ui_script::test_support::{batch, set_text, write_text};
    use acacia_ui_script::{UIPresentationForwarder, UIPresentationProxy, UIProxyError, apply_presentation_messages};

    include!("proxy.rs");
}

/// One canvas mounting `html` in a world wired the way the plugin wires one,
/// with one frame already run so layout has settled.
fn world(html: &str) -> (World, Entity) {
    let (mut world, entity) = bare_world(html, 0);
    frame(&mut world);
    (world, entity)
}

/// A world holding one canvas at `sort_order`, before any frame has run.
fn bare_world(html: &str, sort_order: i16) -> (World, Entity) {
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
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());

    let document = acacia_ui_mount::test_support::document(html);
    let entity = world.spawn();
    let state = build_canvas_state_from_doc(
        &mut world,
        entity,
        &document,
        None,
        UICanvasBuildConfig {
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
    world.resource_mut::<UIDocumentStore>().insert(entity, state);
    (world, entity)
}

/// Mount a second canvas on the same window, above or below the first
/// depending on `sort_order`.
fn add_canvas(world: &mut World, html: &str, sort_order: i16) -> Entity {
    let document = acacia_ui_mount::test_support::document(html);
    let entity = world.spawn();
    let state = build_canvas_state_from_doc(
        world,
        entity,
        &document,
        None,
        UICanvasBuildConfig {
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
    world.resource_mut::<UIDocumentStore>().insert(entity, state);
    entity
}

/// Run one frame in the order the plugin schedules it.
fn frame(world: &mut World) {
    frame_with(world, |_| {});
}

/// [`frame`], running `script` where a script's `Update` runs: after the
/// frame's actions are published and before style and layout settle.
fn frame_with(world: &mut World, script: impl FnOnce(&mut World)) {
    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(world);
    ui_frame_context_system(world);
    step_ui_input(world);
    // A script's `Update` runs here: it reads and writes through the DOM API.
    script(world);
    ui_event_dispatch_system(world);
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    acacia_ui_mount::systems::popup::ui_popup_placement_system(world);
    acacia_ui_mount::systems::semantics::ui_semantics_system(world);
    ui_selection_actions_flush_system(world);
}

/// The identity of the element an authored id names on `canvas`.
fn element(world: &World, canvas: Entity, authored_id: &str) -> Entity {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .element_handle(world, authored_id)
        .expect("the test document authors this id")
}
