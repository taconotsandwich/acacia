use acacia_core::Entity;
use acacia_ecs::World;

use super::MountedUIInstance;
use crate::components::{UIElement, UILayoutState};
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};

/// Parses an SVG `viewBox="min-x min-y width height"` attribute.
pub fn parse_svg_view_box(raw: &str) -> Option<[f32; 4]> {
    let mut parts = raw
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|part| !part.is_empty());
    let min_x = parts.next()?.parse::<f32>().ok()?;
    let min_y = parts.next()?.parse::<f32>().ok()?;
    let width = parts.next()?.parse::<f32>().ok()?;
    let height = parts.next()?.parse::<f32>().ok()?;
    if parts.next().is_some()
        || !min_x.is_finite()
        || !min_y.is_finite()
        || !width.is_finite()
        || !height.is_finite()
        || width < 0.0
        || height < 0.0
    {
        return None;
    }
    Some([min_x, min_y, width, height])
}

/// Computes `[width, height]` from explicit positive SVG attributes or `viewBox`.
pub(crate) fn svg_intrinsic_size(view: UITreeView<'_, '_>, entity: Entity) -> Option<[f32; 2]> {
    if let (Some(w_raw), Some(h_raw)) = (view.value(entity, "width"), view.value(entity, "height"))
        && let (Ok(w), Ok(h)) = (
            w_raw.trim().strip_suffix("px").unwrap_or(w_raw.trim()).parse::<f32>(),
            h_raw.trim().strip_suffix("px").unwrap_or(h_raw.trim()).parse::<f32>(),
        )
        && w.is_finite()
        && h.is_finite()
        && w > 0.0
        && h > 0.0
    {
        return Some([w, h]);
    }
    let vb = parse_svg_view_box(view.value(entity, "viewBox")?)?;
    (vb[2] > 0.0 && vb[3] > 0.0).then_some([vb[2], vb[3]])
}

fn attr_f32(view: UITreeView<'_, '_>, entity: Entity, name: &str, default: f32) -> Option<f32> {
    match view.value(entity, name) {
        None => Some(default),
        Some(raw) => {
            let trimmed = raw.trim();
            let numeric = trimmed.strip_suffix("px").unwrap_or(trimmed);
            let value = numeric.parse::<f32>().ok()?;
            value.is_finite().then_some(value)
        }
    }
}

fn has_svg_ancestor(view: UITreeView<'_, '_>, entity: Entity) -> bool {
    let mut current = view.parent(entity);
    while let Some(anc) = current {
        if view.tag(anc) == "svg" {
            return true;
        }
        current = view.parent(anc);
    }
    false
}

/// Converts `<circle>`, `<line>`, and `<rect>` elements inside `<svg>` into
/// equivalent SVG path `d` strings at mount time.
pub(crate) fn synthesize_svg_shape_path(view: UITreeView<'_, '_>, entity: Entity) -> Option<String> {
    let tag = view.tag(entity);
    if !matches!(tag, "circle" | "line" | "rect") || !has_svg_ancestor(view, entity) {
        return None;
    }
    match tag {
        "circle" => {
            let cx = attr_f32(view, entity, "cx", 0.0)?;
            let cy = attr_f32(view, entity, "cy", 0.0)?;
            let r = attr_f32(view, entity, "r", 0.0)?;
            if r <= 0.0 {
                return None;
            }
            Some(format!(
                "M {} {cy} A {r} {r} 0 1 0 {} {cy} A {r} {r} 0 1 0 {} {cy} Z",
                cx - r,
                cx + r,
                cx - r,
            ))
        }
        "line" => {
            let x1 = attr_f32(view, entity, "x1", 0.0)?;
            let y1 = attr_f32(view, entity, "y1", 0.0)?;
            let x2 = attr_f32(view, entity, "x2", 0.0)?;
            let y2 = attr_f32(view, entity, "y2", 0.0)?;
            Some(format!("M {x1} {y1} L {x2} {y2}"))
        }
        "rect" => {
            let x = attr_f32(view, entity, "x", 0.0)?;
            let y = attr_f32(view, entity, "y", 0.0)?;
            let width = attr_f32(view, entity, "width", 0.0)?;
            let height = attr_f32(view, entity, "height", 0.0)?;
            if width <= 0.0 || height <= 0.0 {
                return None;
            }
            let rx_raw = attr_f32(view, entity, "rx", 0.0)?;
            if rx_raw <= 0.0 {
                return Some(format!("M {x} {y} H {} V {} H {x} Z", x + width, y + height));
            }
            let rx = rx_raw.min(width * 0.5);
            let ry = rx_raw.min(height * 0.5);
            let right = x + width;
            let bottom = y + height;
            Some(format!(
                "M {} {y} H {} A {rx} {ry} 0 0 1 {right} {} V {} A {rx} {ry} 0 0 1 {} {bottom} \
                 H {} A {rx} {ry} 0 0 1 {x} {} V {} A {rx} {ry} 0 0 1 {} {y} Z",
                x + rx,
                right - rx,
                y + ry,
                bottom - ry,
                right - rx,
                x + rx,
                bottom - ry,
                y + ry,
                x + rx,
            ))
        }
        _ => None,
    }
}

impl MountedUIInstance {
    pub(crate) fn refresh_svg_shape_paths(&self, world: &mut World, nodes: &[Entity]) {
        let paths: Vec<Option<String>> = {
            let views = UIWorldViews::new(world);
            let view = views.tree(self);
            nodes
                .iter()
                .map(|&node| synthesize_svg_shape_path(view, node))
                .collect()
        };
        for (&node, path) in nodes.iter().zip(paths) {
            if let Some(mut layout) = world.get_component_mut::<UILayoutState>(node) {
                layout.svg_path = path;
            }
        }
    }

    pub(crate) fn mark_svg_descendants_paint_dirty(&mut self, world: &mut World, svg: Entity) {
        let descendants = collect_pre_order(world, svg);
        for child in descendants.into_iter().skip(1) {
            let is_shape = world
                .get::<UIElement>(child)
                .is_some_and(|el| matches!(el.tag.as_str(), "path" | "circle" | "line" | "rect"));
            if is_shape {
                if let Some(mut layout) = world.get_component_mut::<UILayoutState>(child) {
                    layout.mark(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
                }
                self.geometry_cache.remove(child);
            }
        }
    }
}
