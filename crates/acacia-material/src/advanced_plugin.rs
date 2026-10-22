//! Advanced rendering plugin.
//!
//! Registers the opt-in advanced render-graph passes implemented in
//! [`acacia_post`] (depth copy, SSAO, SSR)
//! and the [`DecalFeature`] from this crate. All features default to disabled
//! so projects that do not configure them pay nothing at runtime.
//!
//! The registered pass DAG looks like:
//!
//! ```text
//! gbuffer -> depth_copy -> ssao -> ssao_blur ----.
//!                       -> decals ---------------+-> deferred_lighting
//!                                                  |
//!                                                  v
//!                                                  ssr -> ssr_composite
//! ```
//!
//! Anything that needs `depth_linear` (SSAO, SSR, decals) implicitly
//! requires [`DepthCopyFeature`]; the plugin registers it automatically when
//! at least one such consumer is enabled.

use acacia_app::{App, Plugin};
use acacia_post::{
    DepthCopyFeature, SsaoConfig, SsaoFeature, SsaoTemporalState, SsrConfig, SsrFeature,
    SsrTemporalState,
};
use acacia_render::{RenderFeature, RenderPipeline};

use crate::decal_feature::DecalFeature;

/// Opt-in toggles for the advanced rendering passes. All features are off by
/// default; turning a feature on registers its [`RenderFeature`] (and any
/// implicit prerequisites such as [`DepthCopyFeature`]) and stores its config
/// as a resource.
///
/// [`RenderFeature`]: acacia_render::feature::RenderFeature
#[derive(Debug, Clone, Default)]
pub struct AdvancedRenderingConfig {
    /// Enable Screen-Space Ambient Occlusion.
    pub ssao: Option<SsaoConfig>,
    /// Enable Screen-Space Reflections.
    pub ssr: Option<SsrConfig>,
    /// Enable deferred decal projection onto the GBuffer.
    pub decals: bool,
}

impl AdvancedRenderingConfig {
    /// True when any feature that reads `depth_linear` is enabled. In that
    /// case the plugin registers [`DepthCopyFeature`] so the read is
    /// satisfied.
    fn needs_depth_copy(&self) -> bool {
        self.ssao.is_some() || self.ssr.is_some() || self.decals
    }
}

fn insert_before_or_append(
    pipeline: &mut RenderPipeline,
    anchor: &str,
    feature: Box<dyn RenderFeature>,
) {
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
/// created a [`RenderPipeline`] and the GBuffer/lighting passes. Pre-lighting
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
        if app.world.get_resource::<RenderPipeline>().is_none() {
            app.add_resource(RenderPipeline::new());
        }

        let cfg = &self.config;
        let pipeline = app.world.resource_mut::<RenderPipeline>();

        // depth_copy is a prerequisite for anything that samples depth_linear.
        if cfg.needs_depth_copy() {
            insert_before_or_append(
                pipeline,
                "acacia::deferred_lighting",
                Box::new(DepthCopyFeature),
            );
        }

        if cfg.decals {
            insert_before_or_append(
                pipeline,
                "acacia::deferred_lighting",
                Box::new(DecalFeature::new()),
            );
        }

        if let Some(ssao_cfg) = cfg.ssao.clone() {
            insert_before_or_append(
                pipeline,
                "acacia::deferred_lighting",
                Box::new(SsaoFeature::with_config(ssao_cfg)),
            );
        }

        if let Some(ssr_cfg) = cfg.ssr.clone() {
            insert_before_or_append(
                pipeline,
                "acacia::tonemap",
                Box::new(SsrFeature::with_config(ssr_cfg)),
            );
        }

        // Store the configs as resources so runtime systems can inspect them.
        if let Some(ssao_cfg) = cfg.ssao.clone() {
            app.world.insert_resource(ssao_cfg);
            // Enable SSAO temporal accumulation by parking the persistent
            // history state in the world. Its presence is what activates the
            // temporal-resolve pass once a valid prior frame exists; the first
            // frame still produces the legacy (history-free) AO output.
            if app.world.get_resource::<SsaoTemporalState>().is_none() {
                app.world.insert_resource(SsaoTemporalState::new());
            }
        }
        if let Some(ssr_cfg) = cfg.ssr.clone() {
            app.world.insert_resource(ssr_cfg);
            // Enable SSR temporal accumulation by parking the persistent history
            // state in the world. Its presence is what activates the
            // temporal-resolve pass once a valid prior frame exists; the first
            // frame still produces the legacy (history-free) SSR output.
            if app.world.get_resource::<SsrTemporalState>().is_none() {
                app.world.insert_resource(SsrTemporalState::new());
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/advanced_plugin/mod.rs"]
mod tests;
