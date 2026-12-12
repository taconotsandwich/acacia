//! The systems tests that reach input and not paint: they route pointer, key
//! or accessibility events.

use crate::test_support::*;
use crate::*;
use acacia_ui_api::UiPointerType;
use acacia_ui_mount::UiActionQueueExt;
use acacia_ui_mount::popup::UiPopupAnchor;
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
mod context_menu;
mod default_actions;
mod double_click;
pub(crate) mod event_delivery;
mod forms;
mod input_change;
mod input_dates;
mod input_files;
mod input_pickers;
mod input_port;
pub(crate) mod key_claims;
pub(crate) mod key_order;
pub(crate) mod key_repeat;
mod keyboard_activation;
mod mounted_wheel;
mod pointer_cancel;
mod pointer_hover;
mod press_focus;
mod scroll_rest;
mod select_keys;
mod select_native;
mod split_drag;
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
include!("screen_flow.rs");
include!("on_screen_keyboard.rs");

use acacia_ecs::World;

use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId};

use acacia_ui_mount::mounted::UiDocumentStore;

use acacia_loader::AssetServer;

use acacia_ui_layout::DirtyFlags;

use acacia_ui_style::Display;

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
