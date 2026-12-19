/// The authored camera component family a camera comes from. A renderer asset
/// is authored for one of them. New families are added as variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum CameraSourceKind {
    Camera3D,
    Camera2D,
}

impl CameraSourceKind {
    /// Whether a game that enables `engine_packages` draws cameras of this
    /// kind: Camera2D when it enables the 2D render package, Camera3D unless it
    /// enables that package without the 3D one. This mirrors the runtime's
    /// `RuntimeConfig::is_2d_only`, so a build bakes renderers for the
    /// pipelines the player assembles.
    #[cfg(any(feature = "authoring", test))]
    pub(crate) fn is_drawn(self, engine_packages: &[String]) -> bool {
        let has = |id: &str| engine_packages.iter().any(|package| package == id);
        match self {
            Self::Camera2D => has("acacia-rendering2d"),
            Self::Camera3D => has("acacia-rendering3d") || !has("acacia-rendering2d"),
        }
    }
}
