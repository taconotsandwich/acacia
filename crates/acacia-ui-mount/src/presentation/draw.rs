//! What a script draws into a `<canvas>` element.

use acacia_core::{Color, Entity, Vector2, Vector4};
use acacia_ecs::World;
use acacia_text::ShapedText;
use acacia_ui_api::value_codec::UIDrawItemPayload;
use acacia_ui_api::{UICommandError, UIDrawKind, UIFillRule};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::LineHeight;

use crate::MountedUIInstance;
use crate::components::{UIElement, UILayoutState};

pub const DRAW_ELEMENT: &str = "canvas";

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct UIDrawItem {
    pub kind: UIDrawKind,
    pub fill_rule: UIFillRule,
    pub bounds: Vector4,
    pub fill: Color,
    pub stroke: Color,
    pub stroke_width: f32,
    pub font_size: f32,
    pub data: String,
}

impl From<UIDrawItemPayload> for UIDrawItem {
    fn from(item: UIDrawItemPayload) -> Self {
        let color = |[r, g, b, a]: [f32; 4]| acacia_core::engine::color(r, g, b, a);
        Self {
            kind: item.kind,
            fill_rule: item.fill_rule,
            bounds: Vector4::from_array(item.bounds),
            fill: color(item.fill),
            stroke: color(item.stroke),
            stroke_width: item.stroke_width,
            font_size: item.font_size,
            data: item.data,
        }
    }
}

impl UIDrawItem {
    /// SVG path data placed at `origin`, filled and then stroked.
    pub fn path(
        data: impl Into<String>,
        origin: Vector2,
        fill: Color,
        stroke: Color,
        stroke_width: f32,
        fill_rule: UIFillRule,
    ) -> Self {
        Self {
            kind: UIDrawKind::Path,
            fill_rule,
            bounds: Vector4::new(origin.x, origin.y, 0.0, 0.0),
            fill,
            stroke,
            stroke_width,
            font_size: 0.0,
            data: data.into(),
        }
    }

    /// A rectangle of `bounds`, its `x`, `y`, width and height, filled and then stroked.
    pub fn rect(bounds: Vector4, fill: Color, stroke: Color, stroke_width: f32) -> Self {
        Self {
            kind: UIDrawKind::Rect,
            fill_rule: UIFillRule::NonZero,
            bounds,
            fill,
            stroke,
            stroke_width,
            font_size: 0.0,
            data: String::new(),
        }
    }

    /// Text drawn at `origin` in `font_size` and `color`, wrapping at `wrap_width` when positive.
    pub fn text(text: impl Into<String>, origin: Vector2, font_size: f32, color: Color, wrap_width: f32) -> Self {
        Self {
            kind: UIDrawKind::Text,
            fill_rule: UIFillRule::NonZero,
            bounds: Vector4::new(origin.x, origin.y, wrap_width, 0.0),
            fill: color,
            stroke: Color::new(0.0, 0.0, 0.0, 0.0),
            stroke_width: 0.0,
            font_size,
            data: text.into(),
        }
    }

    pub(super) fn drawable(&self) -> bool {
        let finite = self.bounds.is_finite() && self.stroke_width.is_finite() && self.stroke_width >= 0.0;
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
    element: Entity,
    items: Vec<UIDrawItem>,
) -> Result<bool, UICommandError> {
    let node = super::element_of(world, state, element)?;
    let is_canvas = world.get::<UIElement>(node).is_some_and(|el| el.tag == DRAW_ELEMENT);
    if !is_canvas {
        return Err(UICommandError::WrongValueKind);
    }
    super::check::draw_items(&items)?;
    let changed = {
        let Some(mut layout) = world.get_component_mut::<UILayoutState>(node) else {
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
    element: Entity,
) -> Result<Vec<UIDrawItem>, UICommandError> {
    let node = super::element_of(world, state, element)?;
    let layout = world.get::<UILayoutState>(node).ok_or(crate::UIHandleRefusal::Stale)?;
    Ok(layout
        .draw_list
        .as_deref()
        .map_or_else(Vec::new, |list| list.items.clone()))
}
