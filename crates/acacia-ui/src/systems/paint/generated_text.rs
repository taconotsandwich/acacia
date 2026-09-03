use super::geometry::append_shaped_text;
use super::*;

/// Emit text held directly by a generated box in its content rectangle.
/// The box background and borders are emitted separately at the border box.
pub(super) fn emit_own_text_geometry(
    style: &ComputedStyle,
    content: &acacia_ui_layout::LayoutResult,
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
