//! The canonical longhand rows.
//!
//! Every fact about a longhand lives on its row. Nothing outside the rows
//! decides how a property parses, what it starts as, whether it inherits, what
//! it damages, how it interpolates, or how an editor edits it.
//!
//! The rows sit one module per reserved identifier range, each holding a macro
//! that appends its own rows to the ones gathered before it. This root lists
//! those groups in identifier order and hands the list to `properties!`, which
//! expands the whole set into the one descriptor table and the one exhaustive
//! `CssProperty::id` match. Every group expands here, so the rows read the
//! names this file imports and a group file imports nothing of its own.

use acacia_ui_api::{UiBlendMode, UiFillRule, UiImageSampler, UiObjectFit};

use super::{UiGrammar, UiPropertyDescriptor, control};
use crate::computed::ComputedStyle;
use crate::parser::advanced::*;
use crate::parser::animation::*;
use crate::parser::clip_path::*;
use crate::parser::color::*;
use crate::parser::filter::*;
use crate::parser::gradient::*;
use crate::parser::grid_tracks::*;
use crate::parser::shorthand::*;
use crate::parser::text_paint::*;
use crate::parser::transform::*;
use crate::parser::values::*;
use crate::property::*;
use crate::transform::BackfaceVisibility;

#[macro_use]
mod box_and_stacking;
#[macro_use]
mod flex;
#[macro_use]
mod grid;
#[macro_use]
mod sizing;
#[macro_use]
mod inset;
#[macro_use]
mod margin;
#[macro_use]
mod padding;
#[macro_use]
mod border_width;
#[macro_use]
mod border_color;
#[macro_use]
mod border_radius;
#[macro_use]
mod border_image;
#[macro_use]
mod background;
#[macro_use]
mod text_and_font;
#[macro_use]
mod effects_and_animation;
#[macro_use]
mod image;
#[macro_use]
mod generated;
#[macro_use]
mod transform;
#[macro_use]
mod outline;
#[macro_use]
mod clip;
#[macro_use]
mod mask;
#[macro_use]
mod filter;
#[macro_use]
mod scrollbar;
#[macro_use]
mod layer_effects;
#[macro_use]
mod drawing;
#[macro_use]
mod text_paint;
#[macro_use]
mod scroll_motion;
#[macro_use]
mod web_css;
#[macro_use]
mod web_markup;
#[macro_use]
mod svg_stroke;
#[macro_use]
mod transform_3d;
#[macro_use]
mod audio_cues;
#[macro_use]
mod border_style;
#[macro_use]
mod typography;
#[macro_use]
mod decoration;
#[macro_use]
mod scroll_snap_insets;
#[macro_use]
mod table_layout;
use audio_cues::{cue_changed, read_cue};
use web_css::apply_grid_edge;

properties! {
    [
        rows_box_and_stacking,
        rows_flex,
        rows_grid,
        rows_sizing,
        rows_inset,
        rows_margin,
        rows_padding,
        rows_border_width,
        rows_border_color,
        rows_border_radius,
        rows_border_image,
        rows_background,
        rows_text_and_font,
        rows_effects_and_animation,
        rows_image,
        rows_generated,
        rows_transform,
        rows_outline,
        rows_clip,
        rows_mask,
        rows_filter,
        rows_scrollbar,
        rows_layer_effects,
        rows_drawing,
        rows_text_paint,
        rows_scroll_motion,
        rows_web_markup,
        rows_scrollbar_parts,
        rows_web_css,
        rows_svg_stroke,
        rows_transform_3d,
        rows_audio_cues,
        rows_border_style,
        rows_typography,
        rows_decoration,
        rows_scroll_snap_insets,
        rows_table_layout,
    ]
}
