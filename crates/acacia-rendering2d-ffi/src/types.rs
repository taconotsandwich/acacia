/// FFI-safe Camera2D layout. The 4-channel background color is flattened so
/// the C# side can use a `Color` struct directly without unsafe-pointer math.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCamera2D {
    pub zoom: f32,
    pub background_color_r: f32,
    pub background_color_g: f32,
    pub background_color_b: f32,
    pub background_color_a: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub target_texture: acacia_scripting_core::types::FfiTextureRef,
    pub zone_anchor: acacia_scripting_core::types::FfiEntity,
    pub culling_mask: u32,
    pub zone_layers: u32,
    pub priority: i32,
    pub clear_mode: u8,
    /// The renderer asset's id as big-endian UUID bytes; all zero names none.
    pub renderer_id: [u8; 16],
    pub scaling_mode: u8,
    pub framing_mode: u8,
    pub pixel_snap_mode: u8,
    pub reference_width: u32,
    pub reference_height: u32,
    pub upscale_filter: u8,
    pub smooth_camera: u8,
}
const _: () = {
    assert!(core::mem::size_of::<FfiCamera2D>() == 128);
    assert!(core::mem::offset_of!(FfiCamera2D, zoom) == 0);
    assert!(core::mem::offset_of!(FfiCamera2D, background_color_r) == 4);
    assert!(core::mem::offset_of!(FfiCamera2D, background_color_g) == 8);
    assert!(core::mem::offset_of!(FfiCamera2D, background_color_b) == 12);
    assert!(core::mem::offset_of!(FfiCamera2D, background_color_a) == 16);
    assert!(core::mem::offset_of!(FfiCamera2D, viewport_x) == 20);
    assert!(core::mem::offset_of!(FfiCamera2D, viewport_y) == 24);
    assert!(core::mem::offset_of!(FfiCamera2D, viewport_width) == 28);
    assert!(core::mem::offset_of!(FfiCamera2D, viewport_height) == 32);
    assert!(core::mem::offset_of!(FfiCamera2D, target_texture) == 40);
    assert!(core::mem::offset_of!(FfiCamera2D, zone_anchor) == 72);
    assert!(core::mem::offset_of!(FfiCamera2D, culling_mask) == 80);
    assert!(core::mem::offset_of!(FfiCamera2D, zone_layers) == 84);
    assert!(core::mem::offset_of!(FfiCamera2D, priority) == 88);
    assert!(core::mem::offset_of!(FfiCamera2D, clear_mode) == 92);
    assert!(core::mem::offset_of!(FfiCamera2D, renderer_id) == 93);
    assert!(core::mem::offset_of!(FfiCamera2D, scaling_mode) == 109);
    assert!(core::mem::offset_of!(FfiCamera2D, framing_mode) == 110);
    assert!(core::mem::offset_of!(FfiCamera2D, pixel_snap_mode) == 111);
    assert!(core::mem::offset_of!(FfiCamera2D, reference_width) == 112);
    assert!(core::mem::offset_of!(FfiCamera2D, reference_height) == 116);
    assert!(core::mem::offset_of!(FfiCamera2D, upscale_filter) == 120);
    assert!(core::mem::offset_of!(FfiCamera2D, smooth_camera) == 121);
};

/// FFI-safe `ParallaxLayer` scalar payload (`scroll_factor`, `repeat_size`, `autoscroll`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiParallaxLayer {
    pub scroll_factor_x: f32,
    pub scroll_factor_y: f32,
    pub repeat_size_x: f32,
    pub repeat_size_y: f32,
    pub autoscroll_x: f32,
    pub autoscroll_y: f32,
}

const _: () = assert!(core::mem::size_of::<FfiParallaxLayer>() == 24);
