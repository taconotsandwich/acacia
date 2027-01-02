/// The authored camera component family a camera comes from. A renderer asset
/// is authored for one of them. New families are added as variants.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum CameraSourceKind {
    Camera3D,
    Camera2D,
}

impl CameraSourceKind {
    /// Whether a game whose render packages registered into `features`
    /// draws cameras of this kind: a kind whose renderer settings a package
    /// describes, or Camera3D, the kind of the pipeline core assembles, when
    /// no package describes Camera2D's. A build so bakes renderers for the
    /// pipelines the player assembles.
    #[cfg(any(feature = "authoring", test))]
    pub(crate) fn is_drawn(self, features: &crate::config::RenderFeatureConstructorRegistry) -> bool {
        let described = |kind| features.renderer_settings(kind).is_some();
        described(self) || (self == Self::Camera3D && !described(Self::Camera2D))
    }
}
