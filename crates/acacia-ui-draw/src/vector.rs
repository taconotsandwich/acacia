//! Painting the drawing an `<img>` shows when its `src` names a vector image.
//!
//! The import left the drawing as filled outlines in its own pixels, so paint
//! fits it the way it fits a raster image -- `object-fit` and
//! `object-position` against the element's box -- then fills each outline
//! through the vector path's fill. Whatever the fit pushes past the box is cut
//! off at it, as a raster image's quad cuts off its overflow.

use std::sync::Arc;

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui_api::UIFillRule;
use acacia_ui_core::UIVectorImage;
use acacia_ui_paint::UIPathVertex;
use lyon_tessellation::path::math::{Point, Transform, vector};

use super::path::{fill_contours, flatten, parse_path};
use super::{NodeGeometry, UIDocumentStore, UITreeView, UIWorldViews, srgb_rgba};
use acacia_ui_mount::mounted::VectorImageSource;
use acacia_ui_mount::systems::geometry::image_values::ui_object_image_layout;

/// Look up what every `<img>`'s `src` names, keep the drawing of each one that
/// names a vector image, and paint again every element whose drawing changed:
/// another `src`, a drawing that finished loading, or one imported again.
///
/// A `src` is looked up every frame, as the image upload looks up a raster
/// one, so a drawing imported after its document mounted still turns up.
pub(super) fn resolve_vector_images(world: &mut World, server: &AssetServer) {
    type CanvasVectorChanges = (Entity, Vec<(Entity, Option<VectorImageSource>)>);
    let mut changed_by_canvas: Vec<CanvasVectorChanges> = Vec::new();
    {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return;
        };
        let views = UIWorldViews::new(world);
        for (&canvas, state) in store.iter() {
            let view = views.tree(state);
            let mut changed = Vec::new();
            for idx in view.pre_order() {
                let current = view.layout_component(idx).and_then(|l| l.vector_image.as_deref());
                if current.is_none() && view.tag(idx) != "img" {
                    continue;
                }
                let key = (view.tag(idx) == "img")
                    .then(|| view.value(idx, "src"))
                    .flatten()
                    .filter(|key| !key.is_empty());
                let next = match (key, current) {
                    (None, _) => None,
                    (Some(key), Some(current)) if current.key == key => {
                        let drawing = current.handle.get();
                        if same_drawing(&drawing, &current.drawing) {
                            continue;
                        }
                        Some(VectorImageSource {
                            key: current.key.clone(),
                            handle: current.handle.clone(),
                            drawing,
                        })
                    }
                    (Some(key), _) => {
                        let handle = if let Some((scheme, rest)) = key.split_once(':')
                            && scheme.eq_ignore_ascii_case("asset")
                        {
                            rest.parse::<acacia_core::AssetId>()
                                .ok()
                                .map(|id| server.load::<UIVectorImage>(id))
                        } else {
                            server.load_key::<UIVectorImage>(key).ok()
                        };
                        handle.map(|handle| VectorImageSource {
                            key: key.to_owned(),
                            drawing: handle.get(),
                            handle,
                        })
                    }
                };
                if next.is_some() || current.is_some() {
                    changed.push((idx, next));
                }
            }
            if !changed.is_empty() {
                changed_by_canvas.push((canvas, changed));
            }
        }
    }
    for (canvas, changed) in changed_by_canvas {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            for (idx, next) in changed {
                state.set_vector_image(world, idx, next);
            }
        });
    }
}

fn same_drawing(a: &Option<Arc<UIVectorImage>>, b: &Option<Arc<UIVectorImage>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// Emit the drawing the `<img>` at `idx` shows, if its `src` names a vector
/// image that has loaded, fitted into its box at `layout`.
pub(super) fn append_vector_image(
    geometry: &mut NodeGeometry,
    view: UITreeView<'_, '_>,
    layout_tree: &acacia_ui_layout::LayoutTree,
    idx: Entity,
    layout: &Rect,
    opacity: f32,
) {
    let drawing = view
        .layout_component(idx)
        .and_then(|l| l.vector_image.as_deref())
        .and_then(|source| source.drawing.as_deref());
    let Some(drawing) = drawing else { return };
    let cb_width =
        acacia_ui_mount::systems::geometry::boxes::containing_block_width(view, layout_tree, idx, layout.width());
    let content = acacia_ui_mount::systems::geometry::boxes::content_paint_box(view.style(idx), layout, cb_width).rect;
    if content.width() <= 0.0 || content.height() <= 0.0 {
        return;
    }
    geometry.replaced_vector = true;
    let area = [content.width(), content.height()];
    // The fit maps the content box onto the drawing, as a raster image samples
    // it; paint wants the drawing placed in the box, which is the inverse.
    let [box_x, _, _, box_y, offset_x, offset_y] =
        ui_object_image_layout(view.style(idx)).sample_transform(drawing.size, area);
    let size = [area[0] / box_x, area[1] / box_y];
    let placement = Transform::scale(size[0] / drawing.size[0], size[1] / drawing.size[1]).then_translate(vector(
        content.x() - offset_x * size[0],
        content.y() - offset_y * size[1],
    ));
    let clip = [
        content.x(),
        content.y(),
        content.x() + content.width(),
        content.y() + content.height(),
    ];
    for (at, shape) in drawing.shapes.iter().enumerate() {
        let rule = if shape.even_odd {
            UIFillRule::EvenOdd
        } else {
            UIFillRule::NonZero
        };
        let color = srgb_rgba(shape.color, opacity);
        match fill_placed(&shape.path, rule, &placement, clip, color) {
            Ok(vertices) => geometry.path_vertices.extend(vertices),
            Err(error) => {
                tracing::warn!(node = ?idx, shape = at, %error, "invalid vector image shape")
            }
        }
    }
}

/// The fill of path `data` drawn through `placement` and cut to the box
/// `clip`, `[left, top, right, bottom]`. The path is placed before it is
/// flattened, so curves are as smooth as the pixels they land on.
fn fill_placed(
    data: &str,
    rule: UIFillRule,
    placement: &Transform,
    clip: [f32; 4],
    color: [f32; 4],
) -> Result<Vec<UIPathVertex>, String> {
    if color[3] <= 0.0 {
        return Ok(Vec::new());
    }
    let contours: Vec<Vec<Point>> = flatten(&parse_path(data)?.transformed(placement))
        .into_iter()
        .filter_map(|contour| clip_contour(contour, clip))
        .collect();
    fill_contours(&contours, rule, [0.0; 2], color)
}

/// `contour` cut to the box `[left, top, right, bottom]`, one side at a time,
/// or `None` when nothing of it is left inside. Every point inside the box
/// keeps the winding it had, so either fill rule still decides it the same.
fn clip_contour(contour: Vec<Point>, [left, top, right, bottom]: [f32; 4]) -> Option<Vec<Point>> {
    // How far inside each side a point lies; negative is outside it.
    let sides: [&dyn Fn(Point) -> f32; 4] = [
        &|point| point.x - left,
        &|point| right - point.x,
        &|point| point.y - top,
        &|point| bottom - point.y,
    ];
    let mut polygon = contour;
    for inside in sides {
        let mut kept = Vec::with_capacity(polygon.len() + 2);
        for at in 0..polygon.len() {
            let (from, to) = (polygon[at], polygon[(at + 1) % polygon.len()]);
            let (a, b) = (inside(from), inside(to));
            if a >= 0.0 {
                kept.push(from);
            }
            if (a >= 0.0) != (b >= 0.0) {
                kept.push(from.lerp(to, a / (a - b)));
            }
        }
        if kept.len() < 3 {
            return None;
        }
        polygon = kept;
    }
    Some(polygon)
}

#[cfg(test)]
#[path = "tests/lib/vector/mod.rs"]
mod tests;
