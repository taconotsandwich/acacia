/// Discriminator for [`FfiLight2D`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiLightType2D(pub i32);

impl FfiLightType2D {
    pub const POINT: Self = Self(0);
    pub const DIRECTIONAL: Self = Self(1);
    pub const AMBIENT: Self = Self(2);
}

/// FFI-safe union of all 2D light component types.
///
/// Fields that are not relevant for a given `light_type` are present for
/// padding / alignment parity and should be treated as zero on read.
///
/// Layout (36 bytes on all targets, all fields `f32` or `i32`):
///   - `light_type`  : i32  — FfiLightType2D discriminator
///   - `color_r/g/b` : f32  — linear-RGB, no alpha
///   - `intensity`   : f32  — linear multiplier
///   - `radius`      : f32  — PointLight2D attenuation cutoff (world units)
///   - `falloff`     : f32  — PointLight2D exponent (1=linear, 2=quadratic)
///   - `direction_x` : f32  — DirectionalLight2D normalized direction X
///   - `direction_y` : f32  — DirectionalLight2D normalized direction Y
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiLight2D {
    pub light_type: FfiLightType2D,
    pub color_r: f32,
    pub color_g: f32,
    pub color_b: f32,
    pub intensity: f32,
    pub radius: f32,
    pub falloff: f32,
    pub direction_x: f32,
    pub direction_y: f32,
}
