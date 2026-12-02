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
fn text_gpu_instance_matches_shader_storage_layout() {
    assert_eq!(std::mem::size_of::<UiTextGpuInstance>(), 64);
    assert_eq!(std::mem::offset_of!(UiTextGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UiTextGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UiTextGpuInstance, uv_min), 16);
    assert_eq!(std::mem::offset_of!(UiTextGpuInstance, uv_max), 24);
    assert_eq!(std::mem::offset_of!(UiTextGpuInstance, color), 32);
    assert_eq!(std::mem::offset_of!(UiTextGpuInstance, sdf_params), 48);
}

#[test]
fn image_gpu_instance_matches_shader_storage_layout() {
    assert_eq!(std::mem::size_of::<UiImageGpuInstance>(), 112);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, uv_min), 16);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, uv_max), 24);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, color), 32);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, tile_origin), 48);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, tile_size), 56);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, tile_spacing), 64);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, repeat_mode), 72);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, corner_radii_x), 80);
    assert_eq!(std::mem::offset_of!(UiImageGpuInstance, corner_radii_y), 96);
}

#[test]
fn rect_gpu_instance_matches_shader_storage_layout() {
    assert_eq!(std::mem::size_of::<UiRectGpuInstance>(), 144);
    assert_eq!(std::mem::offset_of!(UiRectGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UiRectGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UiRectGpuInstance, color), 16);
    assert_eq!(std::mem::offset_of!(UiRectGpuInstance, corner_radii), 32);
    assert_eq!(std::mem::offset_of!(UiRectGpuInstance, border_widths), 48);
    assert_eq!(std::mem::offset_of!(UiRectGpuInstance, border_colors), 64);
    assert_eq!(std::mem::offset_of!(UiRectGpuInstance, border_styles), 128);

    let ring = UiRectInstance::border_ring([0.0, 0.0], [20.0, 20.0], [0.2, 0.3, 0.4, 1.0], [4.0; 4], [2.0; 4]);
    let gpu_default = UiRectGpuInstance::from_rect(ring, None);
    assert_eq!(gpu_default.border_colors, [[0.2, 0.3, 0.4, 1.0]; 4]);
    assert_eq!(gpu_default.border_styles, [UiBorderStyle::Solid as u32; 4]);

    let border = UiRectBorder::per_side(
        [[1.0, 0.0, 0.0, 1.0]; 4],
        [
            UiBorderStyle::Solid,
            UiBorderStyle::Dotted,
            UiBorderStyle::Dashed,
            UiBorderStyle::Double,
        ],
    );
    let gpu_styled = UiRectGpuInstance::from_rect(ring, Some(&border));
    assert_eq!(gpu_styled.border_styles, [0, 1, 2, 3]);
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

    let ring = UiRectInstance::border_ring([1.0, 2.0], [3.0, 4.0], [1.0; 4], [5.0; 4], [2.0, 3.0, 4.0, 5.0]);
    assert_eq!(ring.border_widths, [2.0, 3.0, 4.0, 5.0]);
}

#[test]
fn shadow_instance_size() {
    assert_eq!(std::mem::size_of::<UiShadowInstance>(), 48);
    assert_eq!(std::mem::size_of::<UiShadowGpuInstance>(), 112);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, color), 16);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, shape_rect), 32);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, shadow_radii), 48);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, clip_rect), 64);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, clip_radii), 80);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, blur_radius), 96);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, inset), 100);
    assert_eq!(std::mem::offset_of!(UiShadowGpuInstance, has_clip_cutout), 104);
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
