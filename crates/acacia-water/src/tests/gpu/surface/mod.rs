use super::*;

#[test]
fn surface_uniforms_packs_layer_mask_at_shader_offset() {
    assert_eq!(std::mem::offset_of!(SurfaceUniforms, half_footprint), 112);
    assert_eq!(std::mem::offset_of!(SurfaceUniforms, layer_mask), 120);
    assert_eq!(std::mem::offset_of!(SurfaceUniforms, previous_origin), 128);

    let authored = WaterSurface::default();
    let placed = SurfaceUniforms::zeroed().placed(&authored, Vec3::ZERO, Vec3::ZERO, 0b1010);
    assert_eq!(placed.layer_mask, 0b1010);
}
