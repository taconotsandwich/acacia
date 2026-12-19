//! Plugin-populated registry of render-feature constructors and the shared apply
//! path that merges a compiled [`AcaciaRendererConfig`] through it.
//!
//! The concrete `AcaciaRenderFeature` implementations live in packages downstream of
//! `acacia-render`, so this crate cannot name their constructors. Instead each
//! render package registers, during its plugin build, a constructor for every
//! feature it owns into the world's [`RenderFeatureConstructorRegistry`]. What an
//! authored pipeline can construct then always matches the compiled package
//! composition, and every player type applies the baked config through the single
//! [`apply_authored_pipeline`] path rather than a per-crate builder.

use std::collections::HashMap;

use acacia_binary::Table;
use acacia_ecs::{Resource, World};

use crate::pipeline::log_registered_after_assembly;
use crate::{AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind};

use super::{AcaciaRendererConfig, RenderConfigError, RenderFeatureDiagnostic, merge_pipeline_config_into};

/// Constructs a concrete [`AcaciaRenderFeature`] from a feature's authored settings and
/// the renderer context it is being applied in. The feature id is the registry
/// key, so it is not an argument here.
type FeatureConstructor = Box<
    dyn Fn(&Table, CameraSourceKind) -> Result<Box<dyn AcaciaRenderFeature>, Box<dyn std::error::Error + Send + Sync>>
        + Send
        + Sync,
>;

/// World resource mapping authored feature ids to the constructors that build
/// their concrete [`AcaciaRenderFeature`]. Render packages fill it during their plugin
/// build; [`apply_authored_pipeline`] reads it to compose a baked pipeline.
#[derive(Default)]
pub struct RenderFeatureConstructorRegistry {
    constructors: HashMap<&'static str, FeatureConstructor>,
    assembled: bool,
}

impl Resource for RenderFeatureConstructorRegistry {}

impl RenderFeatureConstructorRegistry {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            constructors: HashMap::new(),
            assembled: false,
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
    /// constructor previously registered under the same id. A constructor
    /// registered once the renderers were assembled is logged as
    /// [`RenderConfigError::RegisteredAfterAssembly`]: the renderers draw
    /// without it until they are assembled again.
    pub fn register(
        &mut self,
        id: &'static str,
        constructor: impl Fn(
            &Table,
            CameraSourceKind,
        ) -> Result<Box<dyn AcaciaRenderFeature>, Box<dyn std::error::Error + Send + Sync>>
        + Send
        + Sync
        + 'static,
    ) {
        if self.assembled {
            log_registered_after_assembly(id.to_owned());
        }
        self.constructors.insert(id, Box::new(constructor));
    }

    /// Record that the renderers were assembled from this registry.
    pub(super) fn mark_assembled(&mut self) {
        self.assembled = true;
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
        context: CameraSourceKind,
    ) -> Result<Box<dyn AcaciaRenderFeature>, RenderConfigError> {
        match self.constructors.get(id) {
            Some(constructor) => {
                constructor(settings, context).map_err(|source| RenderConfigError::FeatureConstructorFailed {
                    id: id.to_owned(),
                    source,
                })
            }
            None => Err(RenderConfigError::UnknownFeatureId { id: id.to_owned() }),
        }
    }
}

/// Merge a compiled [`AcaciaRendererConfig`] into the world's live [`AcaciaRenderer`],
/// constructing authored features through the world's
/// [`RenderFeatureConstructorRegistry`].
///
/// The pipeline is removed and unconditionally reinserted so the borrow checker
/// lets the registry and pipeline be read at once. The merge plans every step
/// before mutating, so a failed merge leaves the reinserted pipeline exactly as
/// it was. Errors if the world has no [`AcaciaRenderer`] or no registry resource.
/// Returns what [`merge_pipeline_config_into`] reports of the features the
/// renderer's rendering path draws without, for the caller to show once.
/// The renderers a project's cameras draw with are assembled by
/// [`assemble_renderers`](super::assemble_renderers), which merges through
/// the same registry.
pub fn apply_authored_pipeline(
    world: &mut World,
    config: &AcaciaRendererConfig,
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    let Some(mut pipeline) = world.remove_resource::<AcaciaRenderer>() else {
        return Err(RenderConfigError::MissingPipeline);
    };
    let outcome = merge_through_registry(world, config, &mut pipeline);
    world.insert_resource(pipeline);
    outcome
}

fn merge_through_registry(
    world: &World,
    config: &AcaciaRendererConfig,
    pipeline: &mut AcaciaRenderer,
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    merge_with(
        world.get_resource::<RenderFeatureConstructorRegistry>().as_deref(),
        config,
        pipeline,
    )
}

/// Merge `config` into `pipeline`, constructing its features through
/// `registry`, or the error that there is none.
pub(super) fn merge_with(
    registry: Option<&RenderFeatureConstructorRegistry>,
    config: &AcaciaRendererConfig,
    pipeline: &mut AcaciaRenderer,
) -> Result<Vec<RenderFeatureDiagnostic>, RenderConfigError> {
    let registry = registry.ok_or(RenderConfigError::MissingConstructorRegistry)?;
    merge_pipeline_config_into(config, pipeline, |id, settings, context| {
        registry
            .construct(id, settings, context)
            .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)
    })
}

#[cfg(test)]
#[path = "../tests/config/registry/mod.rs"]
mod tests;
