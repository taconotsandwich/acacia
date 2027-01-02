/// What a 3D light, reflection probe or probe volume setter refuses. A
/// refused write leaves the component as it was. The variants cross the C ABI
/// by their position, in the order `Light3DError` has in
/// `crates/acacia-bindgen/api/light.toml`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Light3DError {
    #[error("light color channels must be finite and in 0..=1")]
    ColorOutOfRange,
    #[error("light intensity must be finite and non-negative")]
    IntensityOutOfRange,
    #[error("light range must be finite and positive")]
    RangeOutOfRange,
    #[error("light source radius must be finite and non-negative")]
    SourceRadiusOutOfRange,
    #[error("light shadow resolution must be greater than zero")]
    ShadowResolutionOutOfRange,
    #[error("light angular diameter must be finite and in 0..=PI radians")]
    AngularDiameterOutOfRange,
    #[error("spot light angles must be finite and in 0..=PI/2 radians")]
    SpotAngleOutOfRange,
    #[error("spot light inner angle must not exceed its outer angle")]
    InnerAngleExceedsOuter,
    #[error("every side of a light's or probe's size must be finite and positive")]
    SizeOutOfRange,
    #[error("radius must be finite and positive")]
    RadiusOutOfRange,
    #[error("reflection probe center must be finite")]
    CenterOutOfRange,
    #[error("probe blend distance must be finite and non-negative")]
    BlendDistanceOutOfRange,
    #[error("probe volume spacing must be finite and positive")]
    SpacingOutOfRange,
    #[error("only realtime reflection probes can request a capture")]
    NotRealtimeProbe,
    #[error("entity has no ReflectionProbe")]
    MissingReflectionProbe,
    #[error("reflection probe requests resource is not in this app")]
    MissingReflectionProbeRequests,
    #[error("light color temperature must be finite and in 1000..=20000 K")]
    ColorTemperatureOutOfRange,
    #[error("light volumetric intensity must be finite and non-negative")]
    VolumetricIntensityOutOfRange,
    #[error("light shadow bias values must be finite and non-negative")]
    ShadowBiasOutOfRange,
    #[error("light cookie size axes must be finite and positive")]
    CookieSizeOutOfRange,
}
