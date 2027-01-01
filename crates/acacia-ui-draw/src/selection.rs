use super::*;
/// Append the editor-only selection outline as four thin edge rects around
/// `rect` (`[x, y, width, height]`, in canvas layout space). The left/right
/// edges sit between the top/bottom edges so no corner is double-blended, and
/// thickness is clamped to at most half the smaller side. Degenerate rects
/// (zero-size element, non-positive thickness) draw nothing.
pub(super) fn push_selection_highlight(
    builder: &mut DrawListBuilder,
    rect: [f32; 4],
    color: acacia_core::Color,
    thickness: f32,
) {
    let [x, y, w, h] = rect;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let t = thickness.clamp(0.0, (w.min(h) * 0.5).max(0.0));
    if t <= 0.0 {
        return;
    }
    let rgba = [color.r(), color.g(), color.b(), color.a()];
    let edge = |px: f32, py: f32, pw: f32, ph: f32| UIRectInstance::solid([px, py], [pw, ph], rgba);
    builder.push_rect(edge(x, y, w, t));
    builder.push_rect(edge(x, y + h - t, w, t));
    if h > 2.0 * t {
        builder.push_rect(edge(x, y + t, t, h - 2.0 * t));
        builder.push_rect(edge(x + w - t, y + t, t, h - 2.0 * t));
    }
}
