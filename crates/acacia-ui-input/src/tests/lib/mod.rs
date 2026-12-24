//! The systems tests that reach input and not paint: they route pointer, key
//! or accessibility events.

use crate::test_support::*;
use crate::*;
use acacia_ui_api::UIPointerType;
use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::popup::UIPopupAnchor;
use acacia_ui_mount::systems::*;
use acacia_ui_mount::test_support::systems::*;

pub(crate) mod keyed;
mod pointer_order;
pub(crate) mod table;
include!("pointer_scale.rs");
include!("pointer_identity.rs");
include!("gestures.rs");
include!("drag.rs");
include!("cursor.rs");
include!("cursor_picture.rs");
include!("window_routing.rs");
mod close_requests;
mod context_menu;
mod default_actions;
mod double_click;
pub(crate) mod event_delivery;
mod forms;
mod frame_builder;
mod input_change;
mod input_dates;
mod input_files;
mod input_pickers;
pub(crate) mod key_claims;
pub(crate) mod key_order;
pub(crate) mod key_repeat;
mod keyboard_activation;
mod modal_canvases;
mod mounted_wheel;
mod on_screen_keyboard_session;
mod pointer_cancel;
mod pointer_hover;
mod press_focus;
mod scroll_rest;
mod select_keys;
mod select_native;
mod split_drag;
mod text_input_claims;
mod wheel_event;
mod wheel_motion;
mod window_cancellation;
mod window_keyboard;
include!("pointer_capture.rs");
include!("focus_scopes.rs");
include!("focus_navigation.rs");
include!("presentation_focus_moves.rs");
include!("shortcuts.rs");
include!("paint_and_css.rs");
include!("mounted_style.rs");
include!("presentation_states.rs");
include!("native_controls.rs");
include!("control_appearance.rs");
include!("semantics.rs");
include!("controls_and_nine_slice.rs");
include!("text_input_unicode.rs");
include!("text_input_selection.rs");
include!("text_input_clipboard.rs");
include!("text_input_ime.rs");
include!("scrolling.rs");
include!("scrollbars.rs");
include!("scrollbar_buttons.rs");
include!("scroll_anchoring.rs");
pub(crate) mod tree;
include!("scroll_into_view.rs");
include!("overflow.rs");
include!("popup_modal.rs");
include!("popup_authored.rs");
pub(crate) mod popup_tooltip;
include!("inline_layout.rs");
include!("accessibility.rs");
include!("panels.rs");
include!("on_screen_keyboard.rs");

use acacia_core::Entity;
use acacia_ecs::World;

use acacia_ui_api::{UIActionPayloadData, UIEventId, UIEventPhase, UIPropertyId};

use acacia_ui_mount::UIWorldViews;
use acacia_ui_mount::mounted::UIDocumentStore;

use acacia_loader::AssetServer;

use acacia_ui_layout::DirtyFlags;

use acacia_ui_style::Display;

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

#[test]
fn overlapping_buttons_hit_test_highest_z_index() {
    use acacia_ui_mount::UIActionQueueExt;

    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; position: relative; }
#back { position: absolute; left: 10px; top: 10px; width: 80px; height: 40px; z-index: 1; }
#front { position: absolute; left: 10px; top: 10px; width: 80px; height: 40px; z-index: 5; }
</style></head><body>
<button id="back">Back</button>
<button id="front">Front</button>
</body></html>"#;
    let (mut world, entity) = input_canvas(markup, 200, 200);
    let back = node_index(&world, entity, "#back");
    let front = node_index(&world, entity, "#front");

    for pressed in [true, false] {
        world.resource_mut::<acacia_window::WindowInputFrames>().drive_pointer(
            PRIMARY_WINDOW_ID,
            [30.0, 25.0],
            if pressed { &["LeftButton"] } else { &[] },
        );
    }
    route_frame(&mut world);

    let clicked_nodes: Vec<Entity> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.event == UIEventId::Click)
        .map(|record| record.node)
        .collect();
    assert_eq!(clicked_nodes, vec![front]);
    assert!(!clicked_nodes.contains(&back));
}
