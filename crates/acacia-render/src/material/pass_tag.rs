use std::borrow::Cow;
use std::fmt;

#[cfg(any(feature = "authoring", test))]
use acacia_core::AssetId;
#[cfg(any(feature = "authoring", test))]
use acacia_loader::RendererManifest;
use serde::{Deserialize, Serialize};

#[cfg(any(feature = "authoring", test))]
use crate::camera_source::CameraSourceKind;
#[cfg(any(feature = "authoring", test))]
use crate::config::{AcaciaRendererConfig, RenderFeatureConstructorRegistry, renderer_config_kind};

/// The name of the role a material pass plays, which renderers draw passes
/// by. Tags are open: a package or project names its own beside the
/// built-in ones, and a renderer skips every pass whose tag it does not draw.
/// A pass with no tag carries the default, [`MaterialPassTag::OPAQUE`]: the
/// default forward pass.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MaterialPassTag(Cow<'static, str>);

impl MaterialPassTag {
    /// Opaque surfaces in the forward pass, with depth writes.
    pub const OPAQUE: Self = Self(Cow::Borrowed("opaque"));
    /// Blended surfaces, drawn after the opaque ones without depth writes.
    pub const TRANSPARENT: Self = Self(Cow::Borrowed("transparent"));
    /// Shadow-map casters.
    pub const SHADOW: Self = Self(Cow::Borrowed("shadow"));
    /// Depth-only passes.
    pub const DEPTH_ONLY: Self = Self(Cow::Borrowed("depth_only"));
    /// UI quads, drawn by UI paint without depth writes.
    pub const UI: Self = Self(Cow::Borrowed("ui"));
    /// 2D sprites, drawn by `acacia-render2d` without depth writes.
    pub const SPRITE: Self = Self(Cow::Borrowed("sprite"));
    /// The built-in tags. Every built-in renderer accepts all of them
    /// without a diagnostic, so content tagged with them moves between
    /// renderers unchanged.
    pub const BUILT_IN: [Self; 6] = [
        Self::OPAQUE,
        Self::TRANSPARENT,
        Self::SHADOW,
        Self::DEPTH_ONLY,
        Self::UI,
        Self::SPRITE,
    ];

    /// A tag by name. The material shader compiler accepts only names that
    /// are identifiers.
    pub fn new(name: impl Into<Cow<'static, str>>) -> Self {
        Self(name.into())
    }

    /// The tag's authored name.
    pub fn name(&self) -> &str {
        &self.0
    }

    /// Whether the tag is one of [`MaterialPassTag::BUILT_IN`].
    pub fn is_built_in(&self) -> bool {
        Self::BUILT_IN.contains(self)
    }

    /// Whether a pass with this tag writes depth unless it says otherwise:
    /// every tag but [`MaterialPassTag::TRANSPARENT`], [`MaterialPassTag::UI`],
    /// and [`MaterialPassTag::SPRITE`].
    pub fn default_depth_write(&self) -> bool {
        *self != Self::TRANSPARENT && *self != Self::UI && *self != Self::SPRITE
    }
}

impl Default for MaterialPassTag {
    fn default() -> Self {
        Self::OPAQUE
    }
}

impl fmt::Display for MaterialPassTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A build diagnostic about material passes whose tag a renderer of the
/// project does not draw.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MaterialPassTagDiagnostic {
    /// The baked renderer asset `renderer` skips the passes tagged `tag`.
    Skipped { renderer: AssetId, tag: MaterialPassTag },
    /// The plugin-assembled default renderer of `camera` cameras, which a
    /// project with no default renderer of that kind draws with, skips the
    /// passes tagged `tag`.
    SkippedByDefault {
        camera: CameraSourceKind,
        tag: MaterialPassTag,
    },
    /// No renderer of the project draws the passes tagged `tag`.
    Undrawn { tag: MaterialPassTag },
}

#[cfg(any(feature = "authoring", test))]
impl fmt::Display for MaterialPassTagDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Skipped { renderer, tag } => write!(
                f,
                "renderer {renderer} skips the material passes tagged '{tag}': it draws only the built-in tags"
            ),
            Self::SkippedByDefault { camera, tag } => write!(
                f,
                "the default {camera:?} renderer skips the material passes tagged '{tag}': \
                 it draws only the built-in tags"
            ),
            Self::Undrawn { tag } => write!(f, "no renderer in the project draws the material passes tagged '{tag}'"),
        }
    }
}

/// The build diagnostics for the pass `tags` a project's material shaders
/// author, given the `renderers` it bakes for a game whose render packages
/// registered into `features`. Every renderer draws [`MaterialPassTag::BUILT_IN`]
/// plus any custom tags declared on the renderer config (`drawn_pass_tags`) or
/// on an enabled feature's descriptor (`RenderFeatureDescriptor::drawn_pass_tags`),
/// and each plugin-assembled default renderer also draws tags registered via
/// [`RenderFeatureConstructorRegistry::register_drawn_pass_tags`]. Each other
/// tag gets one diagnostic per renderer that skips it, and [`MaterialPassTagDiagnostic::Undrawn`]
/// when no renderer in the project draws it.
#[cfg(any(feature = "authoring", test))]
pub fn material_pass_tag_diagnostics<'a>(
    renderers: &RendererManifest,
    features: &RenderFeatureConstructorRegistry,
    tags: impl IntoIterator<Item = &'a MaterialPassTag>,
) -> Vec<MaterialPassTagDiagnostic> {
    let decoded_renderers: Vec<(AssetId, Option<AcaciaRendererConfig>)> = renderers
        .renderers
        .iter()
        .map(|renderer| (renderer.id, AcaciaRendererConfig::from_binary(&renderer.pipeline).ok()))
        .collect();
    let defaulted: Vec<CameraSourceKind> = decoded_renderers
        .iter()
        .filter(|(id, _)| renderers.defaults.contains(id))
        .filter_map(|(_, config)| config.as_ref().map(renderer_config_kind))
        .collect();
    let built_in_defaults: Vec<CameraSourceKind> = [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D]
        .into_iter()
        .filter(|camera| !defaulted.contains(camera) && camera.is_drawn(features))
        .collect();
    let mut diagnostics = Vec::new();
    for tag in tags.into_iter().filter(|tag| !tag.is_built_in()) {
        let mut any_drawn = false;
        for (renderer_id, config) in &decoded_renderers {
            if config
                .as_ref()
                .is_some_and(|config| features.config_draws_pass_tag(config, tag))
            {
                any_drawn = true;
            } else {
                diagnostics.push(MaterialPassTagDiagnostic::Skipped {
                    renderer: *renderer_id,
                    tag: tag.clone(),
                });
            }
        }
        for camera in &built_in_defaults {
            if features.kind_draws_pass_tag(*camera, tag) {
                any_drawn = true;
            } else {
                diagnostics.push(MaterialPassTagDiagnostic::SkippedByDefault {
                    camera: *camera,
                    tag: tag.clone(),
                });
            }
        }
        if !any_drawn {
            diagnostics.push(MaterialPassTagDiagnostic::Undrawn { tag: tag.clone() });
        }
    }
    diagnostics
}
