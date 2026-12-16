//! Advanced rendering plugin.
//!
//! Registers the opt-in advanced render-graph passes implemented in
//! [`acacia_post`] (depth copy, SSAO, SSR)
//! and the [`AcaciaDecalFeature`] from this crate. All features default to disabled
//! so projects that do not configure them pay nothing at runtime.
//!
//! The registered pass DAG looks like:
//!
//! ```text
//! gbuffer -> depth_copy -> ssao -> ssao_blur ----.
//!                       -> decals ---------------+-> deferred_lighting
//!                       -> ssr_hiz -> ssr -------'
//! ```
//!
//! Anything that needs `depth_linear` (SSAO, SSR, decals) implicitly
//! requires [`AcaciaDepthCopyFeature`]; the plugin registers it automatically when
//! at least one such consumer is enabled.

use acacia_app::{App, Plugin};
use acacia_post::{AcaciaDepthCopyFeature, AcaciaSsaoFeature, AcaciaSsrFeature, SsaoConfig, SsrConfig};
use acacia_render::{AcaciaRenderFeature, AcaciaRenderPipeline};

use crate::decal_feature::AcaciaDecalFeature;
use crate::{AcaciaContactShadowFeature, ContactShadowConfig};

/// Opt-in toggles for the advanced rendering passes. All features are off by
/// default; turning a feature on registers its [`AcaciaRenderFeature`] (and any
/// implicit prerequisites such as [`AcaciaDepthCopyFeature`]) and stores its config
/// as a resource.
///
/// [`AcaciaRenderFeature`]: acacia_render::feature::AcaciaRenderFeature
#[derive(Debug, Clone, Default)]
pub struct AdvancedRenderingConfig {
    /// Enable Screen-Space Ambient Occlusion.
    pub ssao: Option<SsaoConfig>,
    /// Enable Screen-Space Reflections.
    pub ssr: Option<SsrConfig>,
    /// Enable deferred decal projection onto the GBuffer.
    pub decals: bool,
    /// Enable per-light screen-space contact shadows.
    pub contact_shadows: Option<ContactShadowConfig>,
}

impl AdvancedRenderingConfig {
    /// True when any feature that reads `depth_linear` is enabled. In that
    /// case the plugin registers [`AcaciaDepthCopyFeature`] so the read is
    /// satisfied.
    fn needs_depth_copy(&self) -> bool {
        self.ssao.is_some() || self.ssr.is_some() || self.decals || self.contact_shadows.is_some()
    }
}

fn insert_before_or_append(pipeline: &mut AcaciaRenderPipeline, anchor: &str, feature: Box<dyn AcaciaRenderFeature>) {
    if let Some(index) = pipeline.feature_index(anchor) {
        pipeline.insert_feature(index, feature);
    } else {
        pipeline.add_feature(feature);
    }
}

/// Registers the advanced rendering features selected by
/// [`AdvancedRenderingConfig`].
///
/// The plugin assumes that [`UnlitPlugin`] (or another plugin) has already
/// created a [`AcaciaRenderPipeline`] and the GBuffer/lighting passes. Pre-lighting
/// features are inserted before deferred lighting, while SSR is inserted
/// before tonemapping so its HDR composite is visible in the final output.
///
/// [`UnlitPlugin`]: crate::UnlitPlugin
pub struct AdvancedRenderingPlugin {
    config: AdvancedRenderingConfig,
}

impl AdvancedRenderingPlugin {
    /// Plugin with everything disabled. Equivalent to not adding the plugin.
    pub fn new() -> Self {
        Self {
            config: AdvancedRenderingConfig::default(),
        }
    }

    /// Plugin with the given configuration.
    pub fn with_config(config: AdvancedRenderingConfig) -> Self {
        Self { config }
    }
}

impl Default for AdvancedRenderingPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for AdvancedRenderingPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<AcaciaRenderPipeline>().is_none() {
            app.add_resource(AcaciaRenderPipeline::new());
        }

        let cfg = &self.config;
        let pipeline = app.world.resource_mut::<AcaciaRenderPipeline>();

        // depth_copy is a prerequisite for anything that samples depth_linear.
        if cfg.needs_depth_copy() {
            insert_before_or_append(pipeline, "acacia::deferred_lighting", Box::new(AcaciaDepthCopyFeature));
        }

        if cfg.decals {
            insert_before_or_append(
                pipeline,
                "acacia::deferred_lighting",
                Box::new(AcaciaDecalFeature::new()),
            );
        }

        if let Some(ssao_cfg) = cfg.ssao.clone() {
            insert_before_or_append(
                pipeline,
                "acacia::deferred_lighting",
                Box::new(AcaciaSsaoFeature::with_config(ssao_cfg)),
            );
        }

        if let Some(contact) = cfg.contact_shadows {
            insert_before_or_append(
                pipeline,
                "acacia::deferred_lighting",
                Box::new(AcaciaContactShadowFeature::with_config(contact)),
            );
        }

        if let Some(ssr_cfg) = cfg.ssr.clone() {
            insert_before_or_append(
                pipeline,
                "acacia::deferred_lighting",
                Box::new(AcaciaSsrFeature::with_config(ssr_cfg)),
            );
        }

        // Store the configs as resources so runtime systems can inspect them.
        // SSAO and SSR accumulate over the frames of each camera view in the
        // view's own history.
        if let Some(ssao_cfg) = cfg.ssao.clone() {
            app.world.insert_resource(ssao_cfg);
        }
        if let Some(contact) = cfg.contact_shadows {
            app.world.insert_resource(contact);
        }
        if let Some(ssr_cfg) = cfg.ssr.clone() {
            app.world.insert_resource(ssr_cfg);
        }
    }
}

#[cfg(test)]
#[path = "tests/advanced_plugin/mod.rs"]
mod tests;
