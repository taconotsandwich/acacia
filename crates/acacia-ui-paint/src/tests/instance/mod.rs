use super::*;
use bytemuck::Zeroable;

#[test]
fn rect_instance_size() {
    // position(8) + size(8) + color(16) + corner_radii(16) + border_widths(16)
    assert_eq!(std::mem::size_of::<UIRectInstance>(), 64);
}

#[test]
fn text_instance_size() {
    assert_eq!(std::mem::size_of::<UITextInstance>(), 48);
}

#[test]
fn text_gpu_instance_matches_shader_storage_layout() {
    assert_eq!(std::mem::size_of::<UITextGpuInstance>(), 64);
    assert_eq!(std::mem::offset_of!(UITextGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UITextGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UITextGpuInstance, uv_min), 16);
    assert_eq!(std::mem::offset_of!(UITextGpuInstance, uv_max), 24);
    assert_eq!(std::mem::offset_of!(UITextGpuInstance, color), 32);
    assert_eq!(std::mem::offset_of!(UITextGpuInstance, sdf_params), 48);
}

#[test]
fn image_gpu_instance_matches_shader_storage_layout() {
    assert_eq!(std::mem::size_of::<UIImageGpuInstance>(), 112);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, uv_min), 16);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, uv_max), 24);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, color), 32);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, tile_origin), 48);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, tile_size), 56);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, tile_spacing), 64);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, repeat_mode), 72);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, corner_radii_x), 80);
    assert_eq!(std::mem::offset_of!(UIImageGpuInstance, corner_radii_y), 96);
}

#[test]
fn rect_gpu_instance_matches_shader_storage_layout() {
    assert_eq!(std::mem::size_of::<UIRectGpuInstance>(), 144);
    assert_eq!(std::mem::offset_of!(UIRectGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UIRectGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UIRectGpuInstance, color), 16);
    assert_eq!(std::mem::offset_of!(UIRectGpuInstance, corner_radii), 32);
    assert_eq!(std::mem::offset_of!(UIRectGpuInstance, border_widths), 48);
    assert_eq!(std::mem::offset_of!(UIRectGpuInstance, border_colors), 64);
    assert_eq!(std::mem::offset_of!(UIRectGpuInstance, border_styles), 128);

    let ring = UIRectInstance::border_ring([0.0, 0.0], [20.0, 20.0], [0.2, 0.3, 0.4, 1.0], [4.0; 4], [2.0; 4]);
    let gpu_default = UIRectGpuInstance::from_rect(ring, None);
    assert_eq!(gpu_default.border_colors, [[0.2, 0.3, 0.4, 1.0]; 4]);
    assert_eq!(gpu_default.border_styles, [UIBorderStyle::Solid as u32; 4]);

    let border = UIRectBorder::per_side(
        [[1.0, 0.0, 0.0, 1.0]; 4],
        [
            UIBorderStyle::Solid,
            UIBorderStyle::Dotted,
            UIBorderStyle::Dashed,
            UIBorderStyle::Double,
        ],
    );
    let gpu_styled = UIRectGpuInstance::from_rect(ring, Some(&border));
    assert_eq!(gpu_styled.border_styles, [0, 1, 2, 3]);
}

#[test]
fn rect_instance_zeroed() {
    let inst = UIRectInstance::zeroed();
    assert_eq!(inst.position, [0.0, 0.0]);
    assert_eq!(inst.size, [0.0, 0.0]);
    assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(inst.corner_radii, [0.0; 4]);
    assert_eq!(inst.border_widths, [0.0; 4]);
}

#[test]
fn rect_instance_constructors() {
    let solid = UIRectInstance::solid([1.0, 2.0], [3.0, 4.0], [1.0; 4]);
    assert_eq!(solid.corner_radii, [0.0; 4]);
    assert_eq!(solid.border_widths, [0.0; 4]);

    let fill = UIRectInstance::fill([1.0, 2.0], [3.0, 4.0], [1.0; 4], [5.0, 6.0, 7.0, 8.0]);
    assert_eq!(fill.corner_radii, [5.0, 6.0, 7.0, 8.0]);
    assert_eq!(fill.border_widths, [0.0; 4]);

    let ring = UIRectInstance::border_ring([1.0, 2.0], [3.0, 4.0], [1.0; 4], [5.0; 4], [2.0, 3.0, 4.0, 5.0]);
    assert_eq!(ring.border_widths, [2.0, 3.0, 4.0, 5.0]);
}

#[test]
fn shadow_instance_size() {
    assert_eq!(std::mem::size_of::<UIShadowInstance>(), 48);
    assert_eq!(std::mem::size_of::<UIShadowGpuInstance>(), 112);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, position), 0);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, size), 8);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, color), 16);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, shape_rect), 32);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, shadow_radii), 48);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, clip_rect), 64);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, clip_radii), 80);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, blur_radius), 96);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, inset), 100);
    assert_eq!(std::mem::offset_of!(UIShadowGpuInstance, has_clip_cutout), 104);
}

#[test]
fn shadow_instance_zeroed() {
    let inst = UIShadowInstance::zeroed();
    assert_eq!(inst.position, [0.0, 0.0]);
    assert_eq!(inst.size, [0.0, 0.0]);
    assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(inst.corner_radius, 0.0);
    assert_eq!(inst.blur_radius, 0.0);
    assert_eq!(inst.inset, 0.0);
}

#[test]
fn text_instance_zeroed() {
    let inst = UITextInstance::zeroed();
    assert_eq!(inst.position, [0.0, 0.0]);
    assert_eq!(inst.uv_min, [0.0, 0.0]);
    assert_eq!(inst.uv_max, [0.0, 0.0]);
    assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
}
