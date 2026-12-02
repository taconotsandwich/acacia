use super::geometry::append_shaped_text;
use super::*;

use acacia_ui_mount::systems::coordinates::NodeCoordinates;

/// Emit text held directly by a generated box in its content rectangle.
/// The box background and borders are emitted separately at the border box.
pub(super) fn emit_own_text_geometry(
    style: &ComputedStyle,
    content: &acacia_core::Rect,
    shaped: &ShapedText,
    opacity: f32,
) -> NodeGeometry {
    let mut geometry = NodeGeometry::default();
    append_shaped_text(
        &mut geometry,
        style,
        content,
        shaped,
        opacity,
        TextPositioning::Flow,
        style.color,
        None,
    );
    geometry
}

/// Draw one derived box of `owner`, when the document derives one there.
///
/// Nothing about a derived box is cached: the geometry cache is keyed by node
/// index and a derived box has none, so it is emitted every time its owner is
/// drawn. It draws only itself -- a derived box holds no children.
pub(super) fn paint_generated_box(
    view: MountedDom<'_>,
    generated: &GeneratedBoxes,
    layout_tree: &LayoutTree,
    owner: u32,
    slot: PseudoElement,
    coordinates: NodeCoordinates,
    builder: &mut DrawListBuilder,
) {
    let Some(generated_box) = generated.get(owner, slot) else {
        return;
    };
    let style = &generated_box.computed_style;
    if style.display == Display::None || style.visibility == Visibility::Hidden {
        return;
    }
    let layout = layout_tree.layout(generated_box.taffy_node);
    let [origin_x, origin_y] = coordinates.child_origin;
    let absolute = acacia_core::Rect {
        x: origin_x + layout.x,
        y: origin_y + layout.y,
        width: layout.width,
        height: layout.height,
    };
    // A derived box is drawn in its owner's space, so it reaches the canvas
    // through its owner's transform, and a layer above it grows to hold it
    // exactly as it does for an authored box.
    builder.grow_layers(
        coordinates
            .transform
            .map_rect([absolute.x, absolute.y, absolute.width, absolute.height]),
    );
    let cb_width = acacia_ui_mount::systems::geometry::boxes::generated_containing_block_width(
        view,
        layout_tree,
        owner,
        style,
        absolute.width,
    );
    let geometry = emit_node_geometry_with_opacity(
        style,
        &absolute,
        cb_width,
        None,
        style.opacity,
        TextPositioning::Flow,
        None,
        ReplacedImage::None,
        None,
    );
    // A derived box draws its own outline outside itself, in the clip it is
    // drawn in, exactly as its owner does.
    replay_outline_with_opacity(&geometry, builder, 1.0);
    replay_geometry_with_style(&geometry, Some((style, &absolute, coordinates.transform)), builder, 1.0);

    // The box's own text, in the box's content box: a derived box holds text
    // rather than a text child, so there is no child taffy could have put
    // inside the padding.
    let Some(shaped) = generated_box.shaped.as_ref() else {
        return;
    };
    let (inset_x, inset_y) = layout_tree.content_origin(generated_box.taffy_node);
    let (content_width, content_height) = layout_tree.content_box(generated_box.taffy_node);
    let content = acacia_core::Rect {
        x: absolute.x + inset_x,
        y: absolute.y + inset_y,
        width: content_width,
        height: content_height,
    };
    replay_geometry_with_opacity(
        &emit_own_text_geometry(style, &content, shaped, style.opacity),
        builder,
        1.0,
    );
}
