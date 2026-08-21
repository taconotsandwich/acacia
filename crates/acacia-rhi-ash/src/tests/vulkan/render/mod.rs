use super::*;

#[test]
fn index_formats_select_the_matching_vulkan_index_width() {
    assert_eq!(index_type(IndexFormat::Uint16), vk::IndexType::UINT16);
    assert_eq!(index_type(IndexFormat::Uint32), vk::IndexType::UINT32);
}

#[test]
fn viewport_and_scissor_preserve_rhi_top_left_coordinates() {
    // A positive height, not the wgpu-style negative-height flip: the emitted SPIR-V already
    // flips Y, so flipping again here would invert every rendered image.
    let native = viewport([10.0, 20.0, 30.0, 40.0, 0.25, 0.75]);
    assert_eq!(native.x, 10.0);
    assert_eq!(native.y, 20.0);
    assert_eq!(native.width, 30.0);
    assert_eq!(native.height, 40.0);
    assert_eq!(native.min_depth, 0.25);
    assert_eq!(native.max_depth, 0.75);

    let scissor = scissor_rect([2, 3, 100, 200]);
    assert_eq!(scissor.offset, vk::Offset2D { x: 2, y: 3 });
    assert_eq!(
        scissor.extent,
        vk::Extent2D {
            width: 100,
            height: 200
        }
    );
}

#[test]
fn blend_constants_and_stencil_references_preserve_rhi_values() {
    assert_eq!(
        blend_constants(Color {
            r: 0.1,
            g: 0.2,
            b: 0.3,
            a: 0.4,
        }),
        [0.1, 0.2, 0.3, 0.4]
    );
    assert_eq!(stencil_faces(), vk::StencilFaceFlags::FRONT_AND_BACK);
}
