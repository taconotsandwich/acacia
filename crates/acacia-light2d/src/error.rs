/// What a 2D light setter refuses. A refused write leaves the light as it was.
/// The variants cross the C ABI by their position, in the order `Light2DError`
/// has in `crates/acacia-light2d-ffi/api/lighting2d.toml`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Light2DError {
    #[error("2D light color channels must be finite and in 0..=1")]
    ColorOutOfRange,
    #[error("2D light intensity must be finite and non-negative")]
    IntensityOutOfRange,
    #[error("2D point light range must be finite and positive")]
    RangeOutOfRange,
    #[error("2D point light falloff must be finite and positive")]
    FalloffOutOfRange,
    #[error("2D point light dither must be finite and in 0..=1")]
    DitherOutOfRange,
    #[error("2D shadow caster points must be finite")]
    ShapeOutOfRange,
    #[error("2D point light shadow strength must be finite and in 0..=1")]
    ShadowStrengthOutOfRange,
    #[error("2D point light shadow softness must be finite and in 0..=1")]
    ShadowSoftnessOutOfRange,
    #[error("2D spot light angles must be finite and in 0..=PI radians")]
    SpotAngleOutOfRange,
    #[error("2D spot light inner angle must not exceed its outer angle")]
    InnerAngleExceedsOuter,
}
