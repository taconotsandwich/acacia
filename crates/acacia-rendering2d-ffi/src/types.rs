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
