//! Plugin-populated registry of render-feature constructors and the shared apply
//! path that merges a compiled [`PipelineConfig`] through it.
//!
//! The concrete `RenderFeature` implementations live in packages downstream of
//! `acacia-render`, so this crate cannot name their constructors. Instead each
//! render package registers, during its plugin build, a constructor for every
//! feature it owns into the world's [`RenderFeatureConstructorRegistry`]. What an
//! authored pipeline can construct then always matches the compiled package
//! composition, and every player type applies the baked config through the single
//! [`apply_authored_pipeline`] path rather than a per-crate builder.

use std::collections::HashMap;

use acacia_binary::Table;
use acacia_ecs::{Resource, World};

use crate::{RenderFeature, RenderPipeline};

use super::{merge_pipeline_config_into, PipelineConfig, RendererContext};

/// Constructs a concrete [`RenderFeature`] from a feature's authored settings and
/// the renderer context it is being applied in. The feature id is the registry
/// key, so it is not an argument here.
type FeatureConstructor =
    Box<dyn Fn(&Table, RendererContext) -> Result<Box<dyn RenderFeature>, String> + Send + Sync>;

/// World resource mapping authored feature ids to the constructors that build
/// their concrete [`RenderFeature`]. Render packages fill it during their plugin
/// build; [`apply_authored_pipeline`] reads it to compose a baked pipeline.
#[derive(Default)]
pub struct RenderFeatureConstructorRegistry {
    constructors: HashMap<&'static str, FeatureConstructor>,
}

impl Resource for RenderFeatureConstructorRegistry {}

impl RenderFeatureConstructorRegistry {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            constructors: HashMap::new(),
        }
    }

    /// Insert an empty registry into `world` if one is not already present and
    /// return a mutable reference to it, so a plugin can register its
    /// constructors without clobbering the entries other packages added.
    pub fn ensure_in(world: &mut World) -> &mut Self {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::new());
        }
        world
            .get_resource_mut::<Self>()
            .expect("registry inserted above must be present")
    }

    /// Register the constructor for an authored feature id, replacing any
    /// constructor previously registered under the same id.
    pub fn register(
        &mut self,
        id: &'static str,
        constructor: impl Fn(&Table, RendererContext) -> Result<Box<dyn RenderFeature>, String>
            + Send
            + Sync
            + 'static,
    ) {
        self.constructors.insert(id, Box::new(constructor));
    }

    /// Whether a constructor is registered for `id`.
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.constructors.contains_key(id)
    }

    /// Construct the feature for `id`, or error if no package registered one.
    pub fn construct(
        &self,
        id: &str,
        settings: &Table,
        context: RendererContext,
    ) -> Result<Box<dyn RenderFeature>, String> {
        match self.constructors.get(id) {
            Some(constructor) => constructor(settings, context),
            None => Err(format!(
                "unknown render feature ID: \"{id}\"; no constructor was registered for it by \
                 this build's render packages"
            )),
        }
    }
}

/// Merge a compiled [`PipelineConfig`] into the world's live [`RenderPipeline`],
/// constructing authored features through the world's
/// [`RenderFeatureConstructorRegistry`].
///
/// The pipeline is removed and unconditionally reinserted so the borrow checker
/// lets the registry and pipeline be read at once. The merge plans every step
/// before mutating, so a failed merge leaves the reinserted pipeline exactly as
/// it was. Errors if the world has no [`RenderPipeline`] or no registry resource.
pub fn apply_authored_pipeline(world: &mut World, config: &PipelineConfig) -> Result<(), String> {
    let Some(mut pipeline) = world.remove_resource::<RenderPipeline>() else {
        return Err("no RenderPipeline resource present to merge into".to_string());
    };

    let outcome = match world.get_resource::<RenderFeatureConstructorRegistry>() {
        Some(registry) => {
            merge_pipeline_config_into(config, &mut pipeline, |id, settings, context| {
                registry.construct(id, settings, context)
            })
        }
        None => Err(
            "no RenderFeatureConstructorRegistry resource present; render packages populate it \
             during their plugin build before an authored pipeline can be applied"
                .to_string(),
        ),
    };

    world.insert_resource(pipeline);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::RenderGraph;
    use crate::FeatureConfig;
    use crate::RenderTargetConfig;

    struct StubFeature {
        id: &'static str,
    }

    impl RenderFeature for StubFeature {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &str {
            self.id
        }
        fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    }

    fn stub_constructor(
        id: &'static str,
    ) -> impl Fn(&Table, RendererContext) -> Result<Box<dyn RenderFeature>, String> + Send + Sync + 'static
    {
        move |_settings, _context| Ok(Box::new(StubFeature { id }) as Box<dyn RenderFeature>)
    }

    fn pipeline_config(features: Vec<FeatureConfig>) -> PipelineConfig {
        PipelineConfig {
            asset_type: None,
            rendering_path: None,
            render_target: RenderTargetConfig::default(),
            features,
        }
    }

    fn feature_config(id: &str) -> FeatureConfig {
        FeatureConfig {
            id: id.to_string(),
            enabled: true,
            settings: Table::new(),
        }
    }

    #[test]
    fn construct_builds_registered_feature_and_rejects_unknown() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        assert!(!registry.contains("acacia::tonemap"));
        registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
        assert!(registry.contains("acacia::tonemap"));

        let feature = registry
            .construct(
                "acacia::tonemap",
                &Table::new(),
                RendererContext::Renderer3D,
            )
            .expect("registered feature constructs");
        assert_eq!(feature.id(), "acacia::tonemap");

        let err = registry
            .construct(
                "acacia::missing",
                &Table::new(),
                RendererContext::Renderer3D,
            )
            .map(|_| ())
            .unwrap_err();
        assert!(
            err.contains("unknown render feature ID: \"acacia::missing\""),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn apply_merges_config_into_pipeline() {
        let mut world = World::new();
        world.insert_resource(RenderPipeline::new());
        let mut registry = RenderFeatureConstructorRegistry::new();
        registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
        world.insert_resource(registry);

        let config = pipeline_config(vec![feature_config("acacia::tonemap")]);
        apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

        let pipeline = world
            .get_resource::<RenderPipeline>()
            .expect("pipeline reinserted");
        assert_eq!(pipeline.feature_count(), 1);
        assert!(pipeline.has_feature("acacia::tonemap"));
    }

    #[test]
    fn apply_reports_missing_registry() {
        let mut world = World::new();
        world.insert_resource(RenderPipeline::new());

        let config = pipeline_config(vec![]);
        let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
        assert!(
            err.contains("RenderFeatureConstructorRegistry"),
            "unexpected error: {err}"
        );
        // The pipeline is removed before the registry is read, so it must be
        // reinserted even on this error path.
        assert!(world.get_resource::<RenderPipeline>().is_some());
    }

    #[test]
    fn apply_reports_missing_pipeline() {
        let mut world = World::new();
        let mut registry = RenderFeatureConstructorRegistry::new();
        registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
        world.insert_resource(registry);

        let config = pipeline_config(vec![]);
        let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
        assert!(
            err.contains("no RenderPipeline resource present"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn failed_apply_leaves_pipeline_untouched() {
        let mut world = World::new();
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(StubFeature {
            id: "acacia::composite",
        }));
        world.insert_resource(pipeline);

        // Registry is present but the referenced feature is deliberately absent.
        world.insert_resource(RenderFeatureConstructorRegistry::new());

        let config = pipeline_config(vec![feature_config("acacia::unregistered")]);
        let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
        assert!(
            err.contains("unknown render feature ID"),
            "unexpected error: {err}"
        );

        let pipeline = world
            .get_resource::<RenderPipeline>()
            .expect("pipeline still present after failed apply");
        assert_eq!(pipeline.feature_count(), 1);
        assert!(pipeline.has_feature("acacia::composite"));
        assert!(!pipeline.has_feature("acacia::unregistered"));
    }

    #[test]
    fn ensure_in_is_idempotent_and_preserves_registrations() {
        let mut world = World::new();
        RenderFeatureConstructorRegistry::ensure_in(&mut world)
            .register("acacia::tonemap", stub_constructor("acacia::tonemap"));
        // A second ensure_in must not clobber the constructor registered above.
        let registry = RenderFeatureConstructorRegistry::ensure_in(&mut world);
        assert!(registry.contains("acacia::tonemap"));
    }
}
