use super::*;
use bytemuck::Zeroable;

#[test]
fn rect_instance_size() {
    // position(8) + size(8) + color(16) + corner_radii(16) + border_widths(16)
    assert_eq!(std::mem::size_of::<UiRectInstance>(), 64);
}

#[test]
fn text_instance_size() {
    assert_eq!(std::mem::size_of::<UiTextInstance>(), 48);
}

#[test]
fn rect_instance_zeroed() {
    let inst = UiRectInstance::zeroed();
    assert_eq!(inst.position, [0.0, 0.0]);
    assert_eq!(inst.size, [0.0, 0.0]);
    assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(inst.corner_radii, [0.0; 4]);
    assert_eq!(inst.border_widths, [0.0; 4]);
}

#[test]
fn rect_instance_constructors() {
    let solid = UiRectInstance::solid([1.0, 2.0], [3.0, 4.0], [1.0; 4]);
    assert_eq!(solid.corner_radii, [0.0; 4]);
    assert_eq!(solid.border_widths, [0.0; 4]);

    let fill = UiRectInstance::fill([1.0, 2.0], [3.0, 4.0], [1.0; 4], [5.0, 6.0, 7.0, 8.0]);
    assert_eq!(fill.corner_radii, [5.0, 6.0, 7.0, 8.0]);
    assert_eq!(fill.border_widths, [0.0; 4]);

    let ring = UiRectInstance::border_ring(
        [1.0, 2.0],
        [3.0, 4.0],
        [1.0; 4],
        [5.0; 4],
        [2.0, 3.0, 4.0, 5.0],
    );
    assert_eq!(ring.border_widths, [2.0, 3.0, 4.0, 5.0]);
}

#[test]
fn shadow_instance_size() {
    assert_eq!(std::mem::size_of::<UiShadowInstance>(), 48);
}

#[test]
fn shadow_instance_zeroed() {
    let inst = UiShadowInstance::zeroed();
    assert_eq!(inst.position, [0.0, 0.0]);
    assert_eq!(inst.size, [0.0, 0.0]);
    assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(inst.corner_radius, 0.0);
    assert_eq!(inst.blur_radius, 0.0);
    assert_eq!(inst.inset, 0.0);
}

#[test]
fn text_instance_zeroed() {
    let inst = UiTextInstance::zeroed();
    assert_eq!(inst.position, [0.0, 0.0]);
    assert_eq!(inst.uv_min, [0.0, 0.0]);
    assert_eq!(inst.uv_max, [0.0, 0.0]);
    assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
}
