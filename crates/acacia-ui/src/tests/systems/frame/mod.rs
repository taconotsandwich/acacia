//! The systems tests that reach both paint and input: they paint a frame and
//! route events or hit test against what it drew.

use crate::systems::input::tests::*;
use crate::systems::paint::tests::*;
use crate::systems::tests::*;
use crate::systems::*;
use crate::tests::px_value;

mod grid_placement;
mod stacking_tests;

mod gallery;
mod retained_collections;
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
include!("scrollbar_style.rs");
include!("scrollbar_buttons.rs");
include!("overflow.rs");
include!("clip_tree.rs");
include!("clip_path.rs");
include!("popups.rs");
include!("visual_order.rs");
include!("inline_layout.rs");
include!("transforms.rs");
include!("hit_test_alpha.rs");
include!("split.rs");
