//! What shaping a renderer reports of the features it draws without.

use crate::RenderingPath;

/// A feature a renderer draws without, and why. The renderer still draws,
/// without that feature.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderFeatureDiagnostic {
    /// The renderer turns `feature` on, and `path` draws without it.
    #[non_exhaustive]
    NotOnRenderingPath { feature: &'static str, path: RenderingPath },
    /// `path` clusters its lights through `acacia::light_clusters`, which the
    /// renderer does not have, so it shades every light at every pixel.
    #[non_exhaustive]
    NoLightClusters { path: RenderingPath },
    /// The graphics device lacks what `feature` needs, so the renderer drops
    /// it.
    #[non_exhaustive]
    UnsupportedOnDevice { feature: &'static str },
}

impl std::fmt::Display for RenderFeatureDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOnRenderingPath { feature, path } => write!(
                f,
                "render feature \"{feature}\" does not draw on the {path:?} rendering path; the renderer \
                 draws without it"
            ),
            Self::NoLightClusters { path } => write!(
                f,
                "the {path:?} rendering path clusters its lights through \"{}\", which the pipeline \
                 does not have; the renderer shades every light at every pixel",
                super::rendering_path::LIGHT_CLUSTERS
            ),
            Self::UnsupportedOnDevice { feature } => write!(
                f,
                "render feature \"{feature}\" needs what this graphics device lacks; the renderer \
                 draws without it"
            ),
        }
    }
}
