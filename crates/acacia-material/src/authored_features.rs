//! Constructors for the authored render features `acacia-material` (together with
//! `acacia-post`'s `post3d` passes and the `acacia-render3d` crate) implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with a constructor for every catalog
//! feature whose `required_package` is `acacia-rendering3d`. It is called from
//! `UnlitPlugin` build -- the base plugin every render3d composition adds -- so an
//! authored pipeline can construct exactly the 3D features this package
//! composition compiles in. The dimension-neutral post effects register
//! themselves from `acacia-post`.

use acacia_post::{DepthCopyFeature, SsaoConfig, SsaoFeature};
use acacia_render::config::settings::{setting_f32, setting_u32, setting_u32_at_least};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render3d::{indirect_draw_config_from_settings, IndirectDrawFeature};

use crate::{
    DecalFeature, DeferredLightingFeature, ForwardPlusConfig, ForwardPlusLightingFeature,
    GBufferFeature, OpaqueUnlitFeature, ShadowFeature, SkyboxFeature, TransparentFeature,
};

/// Register every `acacia-rendering3d` catalog feature's constructor into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::shadow_csm", |_settings, _context| {
        Ok(Box::new(ShadowFeature))
    });
    registry.register("acacia::forward_plus_lighting", |settings, _context| {
        Ok(Box::new(ForwardPlusLightingFeature::with_config(
            ForwardPlusConfig {
                tile_size: setting_u32_at_least(settings, "tile_size", 16, 1)?,
                cluster_count_z: setting_u32_at_least(settings, "cluster_count_z", 24, 1)?,
                max_lights_per_cluster: setting_u32_at_least(
                    settings,
                    "max_lights_per_cluster",
                    64,
                    1,
                )?,
            },
        )))
    });
    registry.register("acacia::opaque_unlit", |_settings, _context| {
        Ok(Box::new(OpaqueUnlitFeature))
    });
    registry.register("acacia::transparent", |_settings, _context| {
        Ok(Box::new(TransparentFeature))
    });
    registry.register("acacia::gbuffer", |_settings, _context| {
        Ok(Box::new(GBufferFeature))
    });
    registry.register("acacia::depth_copy", |_settings, _context| {
        Ok(Box::new(DepthCopyFeature))
    });
    registry.register("acacia::decals", |_settings, _context| {
        Ok(Box::new(DecalFeature))
    });
    registry.register("acacia::ssao", |settings, _context| {
        Ok(Box::new(SsaoFeature::with_config(SsaoConfig {
            radius: setting_f32(settings, "radius", SsaoConfig::default().radius)?,
            bias: setting_f32(settings, "bias", SsaoConfig::default().bias)?,
            sample_count: setting_u32(
                settings,
                "sample_count",
                SsaoConfig::default().sample_count,
            )?,
            enabled: true,
            history_weight: setting_f32(
                settings,
                "history_weight",
                SsaoConfig::default().history_weight,
            )?,
        })))
    });
    registry.register("acacia::deferred_lighting", |_settings, _context| {
        Ok(Box::new(DeferredLightingFeature))
    });
    registry.register("acacia::skybox", |_settings, _context| {
        Ok(Box::new(SkyboxFeature))
    });
    registry.register("acacia::indirect_draw", |settings, _context| {
        Ok(Box::new(IndirectDrawFeature::with_config(
            indirect_draw_config_from_settings(settings)?,
        )))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_binary::Table;
    use acacia_render::config::{authored_feature_catalog, RendererContext};

    #[test]
    fn registers_exactly_the_render3d_catalog_features() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);

        // Every catalog feature implemented by `acacia-rendering3d` has a
        // constructor, and no feature implemented by another package does.
        for descriptor in authored_feature_catalog() {
            let expected = descriptor.required_package == "acacia-rendering3d";
            assert_eq!(
                registry.contains(descriptor.feature_id),
                expected,
                "feature {} presence must match its acacia-rendering3d ownership",
                descriptor.feature_id
            );
        }

        // Ids the scripting FFI factory can build but the catalog omits (they are
        // engine-internal, not authorable) must NOT be registered here.
        for id in ["acacia::hiz_build", "acacia::ssr", "acacia::gpu_cull"] {
            assert!(
                !registry.contains(id),
                "{id} is not an authored catalog feature and must not be registered"
            );
        }
    }

    #[test]
    fn constructs_a_feature_from_empty_settings() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);

        let feature = registry
            .construct(
                "acacia::opaque_unlit",
                &Table::new(),
                RendererContext::Renderer3D,
            )
            .expect("opaque_unlit constructs from empty settings");
        assert_eq!(feature.id(), "acacia::opaque_unlit");
    }
}
