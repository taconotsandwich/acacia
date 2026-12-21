//! What a script draws into a `<canvas>` element.

use acacia_core::Color;
use acacia_ecs::World;
use acacia_text::ShapedText;
use acacia_ui_api::{UICommandError, UIDrawKind, UIElementId, UIFillRule};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::LineHeight;

use crate::MountedUIInstance;
use crate::components::{UIElement, UILayoutState};

pub const DRAW_ELEMENT: &str = "canvas";

#[derive(Clone, Debug, PartialEq)]
pub struct UIDrawItem {
    pub kind: UIDrawKind,
    pub fill_rule: UIFillRule,
    pub bounds: [f32; 4],
    pub fill: Color,
    pub stroke: Color,
    pub stroke_width: f32,
    pub font_size: f32,
    pub data: String,
}

impl UIDrawItem {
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

#[derive(Clone, Debug)]
pub struct DrawList {
    pub items: Vec<UIDrawItem>,
    pub shapes: Option<DrawShapes>,
}

#[derive(Clone, Debug)]
pub struct DrawShapes {
    pub text: Vec<Option<ShapedText>>,
    pub scale: f32,
    pub device_ratio: f32,
    pub faces: usize,
    pub font: (String, u16, LineHeight),
    pub revision: Option<u64>,
}

pub fn replace_presentation_draw_list(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    items: Vec<UIDrawItem>,
) -> Result<bool, UICommandError> {
    let node = super::element_of(world, state, element)?;
    let is_canvas = world.get::<UIElement>(node).is_some_and(|el| el.tag == DRAW_ELEMENT);
    if !is_canvas || !items.iter().all(UIDrawItem::drawable) {
        return Err(UICommandError::WrongValueKind);
    }
    let changed = {
        let Some(layout) = world.get_component_mut::<UILayoutState>(node) else {
            return Err(crate::UIHandleRefusal::Stale.into());
        };
        let current = layout
            .draw_list
            .as_deref()
            .map_or(&[][..], |list| list.items.as_slice());
        if current == items.as_slice() {
            false
        } else {
            layout.draw_list = (!items.is_empty()).then(|| Box::new(DrawList { items, shapes: None }));
            true
        }
    };
    if changed {
        state.mark_dirty_slot(world, node, DirtyFlags::PAINT_DIRTY);
    }
    Ok(changed)
}

pub fn presentation_draw_list(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Vec<UIDrawItem>, UICommandError> {
    let node = super::element_of(world, state, element)?;
    let layout = world.get::<UILayoutState>(node).ok_or(crate::UIHandleRefusal::Stale)?;
    Ok(layout
        .draw_list
        .as_deref()
        .map_or_else(Vec::new, |list| list.items.clone()))
}
