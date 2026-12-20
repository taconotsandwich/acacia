//! What a script draws into a `<canvas>` element.
//!
//! A draw list is replaced whole, never edited: a script hands over every item
//! the element paints, and the element keeps that list -- painting it each time
//! it is drawn -- until the next replacement. A list never changes the
//! element's box, so replacing one costs a repaint and no relayout.

use acacia_core::Color;
use acacia_ui_api::{UICommandError, UIDrawKind, UIElementId, UIFillRule};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::LineHeight;
use acacia_ui_text::ShapedText;

use crate::MountedUIInstance;

/// The element a script draws into.
pub const DRAW_ELEMENT: &str = "canvas";

/// One item a script draws, in the element's own pixels from the top left of
/// its border box. Colours are straight-alpha sRGB, as a style colour is.
#[derive(Clone, Debug, PartialEq)]
pub struct UIDrawItem {
    /// What the item paints.
    pub kind: UIDrawKind,
    /// How a path decides its inside.
    pub fill_rule: UIFillRule,
    /// Left, top, width and height: a path is offset by the left and top, a
    /// rectangle fills all four, and text starts at the left and top and wraps
    /// at a positive width.
    pub bounds: [f32; 4],
    /// The colour inside a shape, and the colour of text.
    pub fill: Color,
    /// The colour of a shape's stroke.
    pub stroke: Color,
    /// The stroke's width; zero strokes nothing.
    pub stroke_width: f32,
    /// The size text is set in.
    pub font_size: f32,
    /// A path's SVG path data, or the text of a text item.
    pub data: String,
}

impl UIDrawItem {
    /// Whether paint can draw this item: its numbers are finite, its stroke is
    /// not negative, and text has a size to be set in. Path data is read when
    /// the item is painted, as an authored `d` is.
    fn drawable(&self) -> bool {
        let finite = self
            .bounds
            .iter()
            .chain(&[
                self.fill.r,
                self.fill.g,
                self.fill.b,
                self.fill.a,
                self.stroke.r,
                self.stroke.g,
                self.stroke.b,
                self.stroke.a,
            ])
            .all(|value| value.is_finite())
            && self.stroke_width.is_finite()
            && self.stroke_width >= 0.0;
        finite && (self.kind != UIDrawKind::Text || self.font_size.is_finite() && self.font_size > 0.0)
    }
}

/// A draw list as its element holds it.
#[derive(Clone, Debug)]
pub struct DrawList {
    pub items: Vec<UIDrawItem>,
    /// The text items as paint last set them, or `None` until it has.
    pub shapes: Option<DrawShapes>,
}

/// The text of one draw list, set for one scale, one set of faces and one
/// font.
#[derive(Clone, Debug)]
pub struct DrawShapes {
    /// One shape for each item, present for the text items alone.
    pub text: Vec<Option<ShapedText>>,
    /// The display scale the glyphs were placed at.
    pub scale: f32,
    /// The window device pixel ratio used to snap `line-height: normal`.
    pub device_ratio: f32,
    /// How many faces the font system held when the text was set.
    pub faces: usize,
    /// The element's font family, weight and line height the text was set in.
    pub font: (String, u16, LineHeight),
    /// The atlas placement the glyphs point at, or `None` before they point
    /// at any.
    pub revision: Option<u64>,
}

/// Replace everything `element` draws with `items`, reporting whether that
/// changed what it draws.
///
/// Only a `<canvas>` element holds a draw list, and a list paint could not
/// draw is refused whole rather than drawn in part.
pub fn replace_presentation_draw_list(
    state: &mut MountedUIInstance,
    element: UIElementId,
    items: Vec<UIDrawItem>,
) -> Result<bool, UICommandError> {
    let node = super::element_of(state, element)?;
    if state.view().node(node).tag != DRAW_ELEMENT || !items.iter().all(UIDrawItem::drawable) {
        return Err(UICommandError::WrongValueKind);
    }
    let mut live = state.live_node_mut(node).ok_or(crate::UIHandleRefusal::Stale)?;
    let slot = &mut live.state_mut().draw_list;
    let current = slot.as_deref().map_or(&[][..], |list| list.items.as_slice());
    if current == items.as_slice() {
        return Ok(false);
    }
    *slot = (!items.is_empty()).then(|| Box::new(DrawList { items, shapes: None }));
    live.mark_dirty(DirtyFlags::PAINT_DIRTY);
    Ok(true)
}

/// What `element` draws, in the order it was handed over.
pub fn presentation_draw_list(
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Vec<UIDrawItem>, UICommandError> {
    let node = super::element_of(state, element)?;
    let view = state.view();
    let live = view.live_node(node).ok_or(crate::UIHandleRefusal::Stale)?;
    Ok(live
        .state()
        .draw_list
        .as_deref()
        .map_or_else(Vec::new, |list| list.items.clone()))
}
