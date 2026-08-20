use super::*;

#[test]
fn block_rows_use_ceil_division() {
    assert_eq!(block_info(TextureFormat::Bc1RgbaUnorm), (4, 4, 8));
    assert_eq!(7u32.div_ceil(block_info(TextureFormat::Bc1RgbaUnorm).0), 2);
}

#[test]
fn combined_depth_stencil_buffer_copies_select_one_plane() {
    assert!(!copy_aspect_is_compatible(
        TextureFormat::Depth32FloatStencil8,
        TextureAspect::All,
    ));
    assert!(copy_aspect_is_compatible(
        TextureFormat::Depth32FloatStencil8,
        TextureAspect::StencilOnly,
    ));
}

#[test]
fn depth24plus_copy_footprint_regression_is_rejected() {
    // Old wgpu rejected depth24plus copies without a block size; old Metal reported a four-byte depth footprint and allowed them.
    assert!(copy_block_info(TextureFormat::Depth24Plus, TextureAspect::All).is_err());
    assert!(copy_block_info(TextureFormat::Depth24Plus, TextureAspect::DepthOnly).is_err());
    assert!(
        copy_block_info(TextureFormat::Depth24PlusStencil8, TextureAspect::DepthOnly,).is_err()
    );
    assert_eq!(
        copy_block_info(
            TextureFormat::Depth24PlusStencil8,
            TextureAspect::StencilOnly,
        )
        .expect("the stencil aspect has a portable one-byte copy footprint"),
        (1, 1, 1),
    );
}
