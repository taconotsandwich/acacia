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
#[path = "../tests/config/registry/mod.rs"]
mod tests;
