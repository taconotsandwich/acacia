//! Extract visual designer element geometry & CSS positioning metadata from a
//! laid-out [`MountedUIInstance`].

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_mount::systems::coordinates::absolute_node_coordinates;
use acacia_ui_mount::{MountedUIInstance, UITreeView, UIWorldViews};
use acacia_ui_style::{Display, FlexDirection, LengthPercentageAuto, Position, Visibility};

use super::{DesignerElement, DesignerLength, DesignerPosition, intersect_rect, tag_accepts_children};

/// Build a visual-order designer element snapshot for every authored node in
/// `instance` carrying a `acacia-id`.
pub fn extract_designer_elements(world: &World, instance: &MountedUIInstance) -> Vec<DesignerElement> {
    let Some(canvas_size) = instance.last_layout_size else {
        return Vec::new();
    };
    let views = UIWorldViews::new(world);
    let view = views.tree(instance);
    let mut elements = Vec::new();
    let mut paint_order = 0u32;
    let root = view.root();
    walk_node(
        instance,
        view,
        root,
        canvas_size,
        None,
        None,
        0,
        &mut paint_order,
        &mut elements,
    );
    elements
}

#[allow(clippy::too_many_arguments)]
fn walk_node(
    instance: &MountedUIInstance,
    view: UITreeView<'_, '_>,
    entity: Entity,
    canvas_size: [f32; 2],
    parent_authored_id: Option<&str>,
    inherited_clip: Option<[f32; 4]>,
    depth: u32,
    paint_order: &mut u32,
    out: &mut Vec<DesignerElement>,
) {
    let style = view.style(entity);
    if style.display == Display::None {
        return;
    }

    let order = *paint_order;
    *paint_order += 1;

    let coords = absolute_node_coordinates(view, &instance.layout_tree, &instance.inline_layout, entity);
    let rect = coords.map(|c| c.canvas_border_box()).unwrap_or([0.0, 0.0, 0.0, 0.0]);
    let content_rect = node_padding_box(instance, view, entity, rect);

    let next_clip = match (inherited_clip, style.overflow().clip_box(rect)) {
        (Some(prev), Some(box_clip)) => intersect_rect(prev, box_clip),
        (None, Some(box_clip)) => Some(box_clip),
        (prev, None) => prev,
    };

    let current_authored_id = view.element(entity).and_then(|el| el.local_id.as_deref());

    if let (Some(id), Some(el)) = (current_authored_id, view.element(entity)) {
        let parent_box = containing_box(
            instance,
            view,
            entity,
            canvas_size,
            style.position == Position::Absolute,
        );
        let parent_flex_row = matches!(style.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        out.push(DesignerElement {
            id: id.to_string(),
            parent_id: parent_authored_id.map(ToOwned::to_owned),
            tag: el.tag.clone(),
            rect,
            content_rect,
            parent_content_rect: parent_box,
            clip_rect: inherited_clip,
            visible: style.visibility == Visibility::Visible,
            can_accept_children: tag_accepts_children(&el.tag),
            flex_row: parent_flex_row,
            position: designer_position(style.position),
            insets: [
                designer_length(style.inset.left),
                designer_length(style.inset.top),
                designer_length(style.inset.right),
                designer_length(style.inset.bottom),
            ],
            size: [designer_length(style.width), designer_length(style.height)],
            paint_order: order,
            depth,
        });
    }

    let next_parent = current_authored_id.or(parent_authored_id);
    for &child in view.visual_children(entity) {
        if view.is_open_popup(child) {
            continue;
        }
        walk_node(
            instance,
            view,
            child,
            canvas_size,
            next_parent,
            next_clip,
            depth + 1,
            paint_order,
            out,
        );
    }
}

fn containing_box(
    instance: &MountedUIInstance,
    view: UITreeView<'_, '_>,
    entity: Entity,
    canvas_size: [f32; 2],
    padding_box_only: bool,
) -> [f32; 4] {
    let Some(parent) = view.parent(entity) else {
        return [0.0, 0.0, canvas_size[0], canvas_size[1]];
    };
    let Some(parent_coords) = absolute_node_coordinates(view, &instance.layout_tree, &instance.inline_layout, parent)
    else {
        return [0.0, 0.0, canvas_size[0], canvas_size[1]];
    };
    let parent_rect = parent_coords.canvas_border_box();
    node_box(instance, view, parent, parent_rect, padding_box_only)
}

fn node_padding_box(
    instance: &MountedUIInstance,
    view: UITreeView<'_, '_>,
    entity: Entity,
    border_box: [f32; 4],
) -> [f32; 4] {
    node_box(instance, view, entity, border_box, true)
}

fn node_box(
    instance: &MountedUIInstance,
    view: UITreeView<'_, '_>,
    entity: Entity,
    border_box: [f32; 4],
    padding_box_only: bool,
) -> [f32; 4] {
    let Some(taffy_node) = view.taffy_node(entity) else {
        return border_box;
    };
    if !padding_box_only {
        let (cx, cy) = instance.layout_tree.content_origin(taffy_node);
        let (cw, ch) = instance.layout_tree.content_box(taffy_node);
        return [border_box[0] + cx, border_box[1] + cy, cw.max(0.0), ch.max(0.0)];
    }
    let style = view.style(entity);
    let border_l = resolve_lp(style.border_width.left, border_box[2]);
    let border_t = resolve_lp(style.border_width.top, border_box[3]);
    let border_r = resolve_lp(style.border_width.right, border_box[2]);
    let border_b = resolve_lp(style.border_width.bottom, border_box[3]);
    [
        border_box[0] + border_l,
        border_box[1] + border_t,
        (border_box[2] - border_l - border_r).max(0.0),
        (border_box[3] - border_t - border_b).max(0.0),
    ]
}

fn resolve_lp(value: acacia_ui_style::LengthPercentage, basis: f32) -> f32 {
    value.resolve(basis)
}

fn designer_position(position: Position) -> DesignerPosition {
    match position {
        Position::Static => DesignerPosition::Static,
        Position::Relative | Position::Sticky => DesignerPosition::Relative,
        Position::Absolute | Position::Fixed => DesignerPosition::Absolute,
    }
}

fn designer_length(length: LengthPercentageAuto) -> DesignerLength {
    match length {
        LengthPercentageAuto::Px(px) => DesignerLength::Px(px),
        LengthPercentageAuto::Percent(pct) => DesignerLength::Percent(pct),
        LengthPercentageAuto::Calc(id) => DesignerLength::Px(id.evaluate(0.0)),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::None
        | LengthPercentageAuto::MinContent
        | LengthPercentageAuto::MaxContent
        | LengthPercentageAuto::FitContent
        | LengthPercentageAuto::Content
        | LengthPercentageAuto::Stretch => DesignerLength::Auto,
    }
}

#[cfg(all(test, feature = "shell"))]
#[path = "../tests/designer/extract.rs"]
mod tests;
