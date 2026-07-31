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
                Box::new(DecalFeature),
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
mod tests {
    use super::*;
    use crate::{DeferredLightingFeature, GBufferFeature};
    use acacia_post::{CompositeFeature, TonemapFeature};

    fn base_pipeline() -> RenderPipeline {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(GBufferFeature));
        pipeline.add_feature(Box::new(DeferredLightingFeature));
        pipeline.add_feature(Box::new(TonemapFeature::new()));
        pipeline.add_feature(Box::new(CompositeFeature));
        pipeline
    }

    #[test]
    fn empty_config_adds_no_features() {
        let mut app = App::new();
        app.add_plugin(AdvancedRenderingPlugin::new());

        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 0);
    }

    #[test]
    fn enabling_ssao_adds_depth_copy_and_ssao() {
        let mut app = App::new();
        app.add_plugin(AdvancedRenderingPlugin::with_config(
            AdvancedRenderingConfig {
                ssao: Some(SsaoConfig::default()),
                ..Default::default()
            },
        ));

        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 2);
        assert!(app.world.get_resource::<SsaoConfig>().is_some());
    }

    #[test]
    fn enabling_decals_alone_adds_depth_copy() {
        let mut app = App::new();
        app.add_plugin(AdvancedRenderingPlugin::with_config(
            AdvancedRenderingConfig {
                decals: true,
                ..Default::default()
            },
        ));

        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 2);
    }

    #[test]
    fn all_features_enabled_registers_full_set() {
        let mut app = App::new();
        app.add_resource(base_pipeline());
        app.add_plugin(AdvancedRenderingPlugin::with_config(
            AdvancedRenderingConfig {
                ssao: Some(SsaoConfig::default()),
                ssr: Some(SsrConfig::default()),
                decals: true,
            },
        ));

        // Four base features plus depth_copy, ssao, decals, and SSR.
        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 8);

        let ids: Vec<&str> = pipeline
            .feature_info()
            .into_iter()
            .map(|info| info.id)
            .collect();
        assert_eq!(
            ids,
            vec![
                "acacia::gbuffer",
                "acacia::depth_copy",
                "acacia::decals",
                "acacia::ssao",
                "acacia::deferred_lighting",
                "acacia::ssr",
                "acacia::tonemap",
                "acacia::composite",
            ]
        );
        assert!(pipeline.validate().is_ok());
    }
}
