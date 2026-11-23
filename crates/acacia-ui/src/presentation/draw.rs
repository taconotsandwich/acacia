//! What a script draws into a `<ui-draw>` element.
//!
//! A draw list is replaced whole, never edited: a script hands over every item
//! the element paints, and the element keeps that list -- painting it each time
//! it is drawn -- until the next replacement. A list never changes the
//! element's box, so replacing one costs a repaint and no relayout.

use acacia_ui_api::{UiCommandError, UiDrawKind, UiElementId, UiFillRule};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::LineHeight;
use acacia_ui_text::ShapedText;

use crate::MountedUiInstance;

/// The element a script draws into.
pub const DRAW_ELEMENT: &str = "ui-draw";

/// One item a script draws, in the element's own pixels from the top left of
/// its border box. Colours are straight-alpha sRGB, as a style colour is.
#[derive(Clone, Debug, PartialEq)]
pub struct UiDrawItem {
    /// What the item paints.
    pub kind: UiDrawKind,
    /// How a path decides its inside.
    pub fill_rule: UiFillRule,
    /// Left, top, width and height: a path is offset by the left and top, a
    /// rectangle fills all four, and text starts at the left and top and wraps
    /// at a positive width.
    pub bounds: [f32; 4],
    /// The colour inside a shape, and the colour of text.
    pub fill: [f32; 4],
    /// The colour of a shape's stroke.
    pub stroke: [f32; 4],
    /// The stroke's width; zero strokes nothing.
    pub stroke_width: f32,
    /// The size text is set in.
    pub font_size: f32,
    /// A path's SVG path data, or the text of a text item.
    pub data: String,
}

impl UiDrawItem {
    /// Whether paint can draw this item: its numbers are finite, its stroke is
    /// not negative, and text has a size to be set in. Path data is read when
    /// the item is painted, as an authored `d` is.
    fn drawable(&self) -> bool {
        let finite = self
            .bounds
            .iter()
            .chain(&self.fill)
            .chain(&self.stroke)
            .all(|value| value.is_finite())
            && self.stroke_width.is_finite()
            && self.stroke_width >= 0.0;
        finite
            && (self.kind != UiDrawKind::Text || self.font_size.is_finite() && self.font_size > 0.0)
    }
}

/// A draw list as its element holds it.
#[derive(Clone, Debug)]
pub(crate) struct DrawList {
    pub(crate) items: Vec<UiDrawItem>,
    /// The text items as paint last set them, or `None` until it has.
    pub(crate) shapes: Option<DrawShapes>,
}

/// The text of one draw list, set for one scale, one set of faces and one
/// font.
#[derive(Clone, Debug)]
pub(crate) struct DrawShapes {
    /// One shape for each item, present for the text items alone.
    pub(crate) text: Vec<Option<ShapedText>>,
    /// The display scale the glyphs were placed at.
    pub(crate) scale: f32,
    /// How many faces the font system held when the text was set.
    pub(crate) faces: usize,
    /// The element's font family, weight and line height the text was set in.
    pub(crate) font: (String, u16, LineHeight),
    /// The atlas placement the glyphs point at, or `None` before they point
    /// at any.
    pub(crate) revision: Option<u64>,
}

/// Replace everything `element` draws with `items`, reporting whether that
/// changed what it draws.
///
/// Only a `<ui-draw>` element holds a draw list, and a list paint could not
/// draw is refused whole rather than drawn in part.
pub fn replace_presentation_draw_list(
    state: &mut MountedUiInstance,
    element: UiElementId,
    items: Vec<UiDrawItem>,
) -> Result<bool, UiCommandError> {
    let node = super::element_of(state, element)?;
    if state.view().node(node).tag != DRAW_ELEMENT || !items.iter().all(UiDrawItem::drawable) {
        return Err(UiCommandError::WrongValueKind);
    }
    let slot = &mut state.nodes[node as usize].draw_list;
    let current = slot
        .as_deref()
        .map_or(&[][..], |list| list.items.as_slice());
    if current == items.as_slice() {
        return Ok(false);
    }
    *slot = (!items.is_empty()).then(|| {
        Box::new(DrawList {
            items,
            shapes: None,
        })
    });
    state.mark_dirty(node, DirtyFlags::PAINT_DIRTY);
    Ok(true)
}

/// What `element` draws, in the order it was handed over.
pub fn presentation_draw_list(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<Vec<UiDrawItem>, UiCommandError> {
    let node = super::element_of(state, element)?;
    Ok(state.nodes[node as usize]
        .draw_list
        .as_deref()
        .map_or_else(Vec::new, |list| list.items.clone()))
}
