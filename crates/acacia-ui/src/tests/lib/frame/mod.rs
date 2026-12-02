//! The systems tests that reach more than one layer: they paint a frame and
//! route events against what it drew, or run the frame a script is scheduled
//! in.

use acacia_ui_input::test_support::*;

use acacia_ui_draw::ui_paint_system;

use acacia_ecs::World;

use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId};

use acacia_ui_mount::UiActionQueueExt;

use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode};

use acacia_ui_mount::mounted::UiDocumentStore;

use acacia_ui_layout::DirtyFlags;

use {
    acacia_ui_paint::UiDrawList, acacia_ui_paint::UiOverlayDrawList, acacia_ui_paint::UiScreenCameraDrawList,
    acacia_ui_paint::UiWorldSpaceDrawList,
};

use acacia_ui_text::{FontSystem, GlyphAtlas};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use acacia_ui_draw::test_support::*;
use acacia_ui_mount::popup::UiPopupAnchor;
use acacia_ui_mount::systems::*;
use acacia_ui_mount::test_support::px_value;
use acacia_ui_mount::test_support::systems::*;

mod gallery;
mod retained_collections;
mod script;
include!("interaction_policy.rs");
mod canvas_mount;
mod caret_blink;
mod key_order;
mod key_repeat;
include!("native_controls.rs");
include!("control_appearance.rs");
include!("radio_progress.rs");
include!("select.rs");
include!("controls_and_nine_slice.rs");
include!("text_input_unicode.rs");
include!("text_input_placeholder.rs");
include!("text_input_selection.rs");
include!("field_content.rs");
include!("selection_fragment.rs");
include!("text_input_clipboard.rs");
include!("text_input_undo.rs");
include!("text_input_ime.rs");
include!("text_input_variants.rs");
include!("text_input_binding.rs");
include!("scrolling.rs");
include!("scrollbars.rs");
include!("scroll_css_parity.rs");
include!("scrollbar_style.rs");
include!("scrollbar_buttons.rs");
include!("split.rs");
include!("masks.rs");

#[cfg(feature = "dimension-3d")]
#[test]
fn world_space_ray_pointer_hits_and_clicks_through_input_port() {
    use acacia_ecs::GlobalTransform3D;
    use acacia_ui_api::UiPointerType;
    use acacia_window::{PointerId, WindowInputFrames};

    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
#hit { width: 100px; height: 50px; }
</style></head><body><button id="hit">World</button></body></html>"#;
    let (mut world, entity) =
        input_canvas_with_mode(doc, 200, 100, 1.0, acacia_ui_mount::canvas::RenderMode::WorldSpace);
    let hit = node_index(&world, entity, "#hit");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let placement = world.spawn();
    world.add_component(placement, GlobalTransform3D::identity());
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        state.world_placement = Some(placement);
        state.world_size = [2.0, 1.0];
        state.pixels_per_unit = 100.0;
    }

    // Ray aimed at [-0.5, 0.25, 0.0] maps to (50px, 25px) inside #hit even with 2D offscreen.
    for buttons in [&["LeftButton"][..], &[]] {
        world.resource_mut::<WindowInputFrames>().begin_frame();
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
        world.resource_mut::<WindowInputFrames>().drive_ray_pointer(
            PRIMARY_WINDOW_ID,
            PointerId(4),
            [-0.5, 0.25, 2.0],
            [0.0, 0.0, -1.0],
            [-999.0, -999.0],
            buttons,
        );
        step_ui_input(&mut world);
    }

    let clicked = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .find_map(|r| match (r.event.what(), r.event.payload.data().ok()?) {
            ((UiEventId::Click, UiEventPhase::End), UiActionPayloadData::Pointer(facts)) => {
                Some((r.node, facts.pointer_type))
            }
            _ => None,
        });
    assert_eq!(clicked, Some((hit, UiPointerType::Ray)));
}
