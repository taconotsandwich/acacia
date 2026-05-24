//! Advanced rendering plugin.
//!
//! Registers the opt-in advanced render-graph passes implemented in
//! [`acacia_post`] (depth copy, HiZ pyramid, SSAO, SSR, volumetric lighting)
//! and the [`DecalFeature`] from this crate. All features default to disabled
//! so projects that do not configure them pay nothing at runtime.
//!
//! The registered pass DAG looks like:
//!
//! ```text
//! gbuffer -> depth_copy -> hiz_build
//!                       -> ssao -> ssao_blur ----.
//!                       -> decals ---------------+-> deferred_lighting -> ...
//! volumetric_scatter -> volumetric_integrate ----'
//!                                                 \
//!                                                  -> ssr -> ssr_composite
//! ```
//!
//! Anything that needs `depth_linear` (SSAO, SSR, HiZ, decals) implicitly
//! requires [`DepthCopyFeature`]; the plugin registers it automatically when
//! at least one such consumer is enabled.

use acacia_app::{App, Plugin};
use acacia_post::{
    DepthCopyFeature, HiZBuildFeature, HiZConfig, SsaoConfig, SsaoFeature, SsaoTemporalState,
    SsrConfig, SsrFeature, SsrTemporalState, VolumetricConfig, VolumetricFeature,
};
use acacia_render::RenderPipeline;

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
    /// Enable froxel-based volumetric lighting.
    pub volumetric: Option<VolumetricConfig>,
    /// Enable hierarchical-Z pyramid construction (occlusion culling, SSR).
    pub hiz: Option<HiZConfig>,
    /// Enable deferred decal projection onto the GBuffer.
    pub decals: bool,
}

impl AdvancedRenderingConfig {
    /// True when any feature that reads `depth_linear` is enabled. In that
    /// case the plugin registers [`DepthCopyFeature`] so the read is
    /// satisfied.
    fn needs_depth_copy(&self) -> bool {
        self.ssao.is_some() || self.ssr.is_some() || self.hiz.is_some() || self.decals
    }
}

/// Registers the advanced rendering features selected by
/// [`AdvancedRenderingConfig`].
///
/// The plugin assumes that [`UnlitPlugin`] (or another plugin) has already
/// created a [`RenderPipeline`] and the GBuffer/lighting passes. It only
/// appends the additional passes; pass ordering is enforced by the render
/// graph's data dependencies (e.g. SSAO reads `depth_linear`, so it runs
/// after `depth_copy`).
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
            pipeline.add_feature(Box::new(DepthCopyFeature));
        }

        if let Some(hiz_cfg) = cfg.hiz.clone() {
            pipeline.add_feature(Box::new(HiZBuildFeature::with_config(hiz_cfg)));
        }

        if let Some(ssao_cfg) = cfg.ssao.clone() {
            pipeline.add_feature(Box::new(SsaoFeature::with_config(ssao_cfg)));
        }

        if cfg.decals {
            pipeline.add_feature(Box::new(DecalFeature));
        }

        if let Some(vol_cfg) = cfg.volumetric.clone() {
            pipeline.add_feature(Box::new(VolumetricFeature::with_config(vol_cfg)));
        }

        if let Some(ssr_cfg) = cfg.ssr.clone() {
            pipeline.add_feature(Box::new(SsrFeature::with_config(ssr_cfg)));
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
        if let Some(vol_cfg) = cfg.volumetric.clone() {
            app.world.insert_resource(vol_cfg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn volumetric_does_not_pull_in_depth_copy() {
        let mut app = App::new();
        app.add_plugin(AdvancedRenderingPlugin::with_config(
            AdvancedRenderingConfig {
                volumetric: Some(VolumetricConfig::default()),
                ..Default::default()
            },
        ));

        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 1);
        assert!(app.world.get_resource::<VolumetricConfig>().is_some());
    }

    #[test]
    fn all_features_enabled_registers_full_set() {
        let mut app = App::new();
        app.add_plugin(AdvancedRenderingPlugin::with_config(
            AdvancedRenderingConfig {
                ssao: Some(SsaoConfig::default()),
                ssr: Some(SsrConfig::default()),
                volumetric: Some(VolumetricConfig::default()),
                hiz: Some(HiZConfig::default()),
                decals: true,
            },
        ));

        // depth_copy + hiz + ssao + decals + volumetric + ssr = 6 features.
        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 6);
    }
}
