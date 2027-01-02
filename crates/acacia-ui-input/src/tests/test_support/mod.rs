use crate::*;
pub(crate) use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::systems::*;

use acacia_ui_mount::popup::UIPopupAnchor;

use acacia_ui_mount::semantics::{UISemanticRole, UISemanticValue};
use acacia_ui_mount::test_support::systems::*;
use {acacia_window::WindowCommand, acacia_window::WindowCommands};

use acacia_ui_mount::popup::UIPopupBehavior;

use acacia_core::Entity;
use acacia_ecs::World;

use acacia_ui_api::{UIActionPayloadData, UIEventId, UIEventPhase, UIPropertyId};

use acacia_ui_mount::UIWorldViews;
use acacia_ui_mount::mounted::UIDocumentStore;

use acacia_ui_layout::DirtyFlags;

#[cfg(test)]
use {
    acacia_ui_paint::UIDrawList, acacia_ui_paint::UIOverlayDrawList, acacia_ui_paint::UIScreenCameraDrawList,
    acacia_ui_paint::UIWorldSpaceDrawList,
};

#[cfg(test)]
use acacia_text::{FontSystem, GlyphAtlas};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

pub mod event_delivery;
pub mod key_claims;
pub mod key_order;
pub mod key_repeat;
pub mod keyed;
#[cfg(test)]
pub mod popup_tooltip;
pub mod table;
pub mod tree;
include!("gestures.rs");
include!("drag.rs");
include!("window_routing.rs");
include!("pointer_capture.rs");
include!("focus_scopes.rs");
include!("focus_navigation.rs");
include!("shortcuts.rs");
include!("paint_and_css.rs");
include!("presentation_states.rs");
include!("native_controls.rs");
include!("semantics.rs");
include!("controls_and_nine_slice.rs");
include!("text_input_unicode.rs");
include!("text_input_selection.rs");
include!("text_input_clipboard.rs");
include!("text_input_ime.rs");
include!("scrolling.rs");
include!("scrollbars.rs");
include!("popup_modal.rs");

pub mod popup_authored;

pub mod panels;

/// Polls [`acacia_input::engine::InputState`] for one bare-world test frame,
/// updating providers, gameplay gestures, and clock time.
pub fn poll_input_for_test(world: &mut World) {
    use acacia_input::cursor::CursorState;
    use acacia_input::provider::PendingInputProviders;
    use acacia_input::{Input, InputProvider, engine::InputState};
    use acacia_input_core::window_feed::WindowFramesFeed;

    let mut input = InputState::from_input(
        world
            .remove_resource::<Input>()
            .unwrap_or_else(acacia_input::engine::input_new),
    );
    if world.get_resource::<CursorState>().is_none() {
        world.insert_resource(CursorState::new());
    }
    let mut added_provider = false;
    if let Some(mut pending) = world.get_resource_mut::<PendingInputProviders>() {
        for provider in pending.0.drain(..) {
            input.add_provider(provider);
            added_provider = true;
        }
    }
    input.enable_ui_actions();
    let delta = world
        .get_resource::<acacia_app::Time>()
        .map_or(1.0 / 60.0, |time| f64::from(time.delta_time()));
    let has_manual_raw_keyboard = !added_provider
        && input.providers.devices().is_empty()
        && (!input.raw_state.keyboard.text_events_this_frame().is_empty() || !input.raw_state.keyboard.held.is_empty());
    if has_manual_raw_keyboard {
        input.time += delta;
        input.frame_delta = delta;
        input.frame += 1;
    } else {
        let _ = input.poll_tick(delta);
    }
    if let Some(feed) = world.get_resource::<WindowFramesFeed>() {
        input.set_double_click_thresholds(feed.double_click.interval_secs, feed.double_click.slop_logical);
        for win in &feed.windows {
            input.register_cursor_window(win.window);
            if let Ok(mut rec) = input.gestures.lock() {
                rec.recognize_gameplay(win.window, win.scale_factor, &win.pointers);
            }
        }
    }
    world.insert_resource(input.into_input());
}

/// Runs the full bare-world UI input cycle across `acacia-window`,
/// `acacia-input`, and `acacia-ui-input`.
pub fn step_ui_input(world: &mut World) {
    acacia_window::sync_window_input_feed(world);
    poll_input_for_test(world);
    ui_input_system(world);
    acacia_window::sync_input_cursor_commands(world);
}

/// Put the pointer at `position` holding nothing, and route that frame.
pub(crate) fn hover_at(world: &mut World, position: [f32; 2]) {
    report_pointer(world, PRIMARY_WINDOW_ID, position, &[]);
}
