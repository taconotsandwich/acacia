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
use acacia_core::AssetId;
use acacia_ecs::{Resource, World};

use crate::{AcaciaRenderFeature, AcaciaRenderPipeline, CameraRenderers};

use super::{AcaciaRendererConfig, AcaciaRendererContext, RenderConfigError, merge_pipeline_config_into};

/// Constructs a concrete [`AcaciaRenderFeature`] from a feature's authored settings and
/// the renderer context it is being applied in. The feature id is the registry
/// key, so it is not an argument here.
type FeatureConstructor = Box<
    dyn Fn(
            &Table,
            AcaciaRendererContext,
        ) -> Result<Box<dyn AcaciaRenderFeature>, Box<dyn std::error::Error + Send + Sync>>
        + Send
        + Sync,
>;

/// World resource mapping authored feature ids to the constructors that build
/// their concrete [`AcaciaRenderFeature`]. Render packages fill it during their plugin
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
        constructor: impl Fn(
            &Table,
            AcaciaRendererContext,
        ) -> Result<Box<dyn AcaciaRenderFeature>, Box<dyn std::error::Error + Send + Sync>>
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
        context: AcaciaRendererContext,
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

/// Merge a compiled [`AcaciaRendererConfig`] into the world's live [`AcaciaRenderPipeline`],
/// constructing authored features through the world's
/// [`RenderFeatureConstructorRegistry`].
///
/// The pipeline is removed and unconditionally reinserted so the borrow checker
/// lets the registry and pipeline be read at once. The merge plans every step
/// before mutating, so a failed merge leaves the reinserted pipeline exactly as
/// it was. Errors if the world has no [`AcaciaRenderPipeline`] or no registry resource.
/// Returns what [`merge_pipeline_config_into`] reports of the features the
/// renderer's rendering path draws without, for the caller to show once.
pub fn apply_authored_pipeline(
    world: &mut World,
    config: &AcaciaRendererConfig,
) -> Result<Vec<String>, RenderConfigError> {
    let Some(mut pipeline) = world.remove_resource::<AcaciaRenderPipeline>() else {
        return Err(RenderConfigError::MissingPipeline);
    };
    let outcome = merge_through_registry(world, config, &mut pipeline);
    world.insert_resource(pipeline);
    outcome
}

/// Compose `config` onto a copy of the world's live [`AcaciaRenderPipeline`] and keep
/// it in [`CameraRenderers`] as the pipeline of `renderer`, for the cameras that
/// name it. Called before the default renderer merges into the live pipeline,
/// so every camera renderer composes onto the plugin baseline.
///
/// The copy shares each plugin feature it keeps with the live pipeline, and
/// builds afresh every feature `config` configures, so two renderers never
/// share the caches such a feature owns. The live pipeline is left as it was.
/// Returns what [`apply_authored_pipeline`] does.
pub fn compose_camera_renderer(
    world: &mut World,
    renderer: AssetId,
    kind: crate::CameraSourceKind,
    config: &AcaciaRendererConfig,
) -> Result<Vec<String>, RenderConfigError> {
    let Some(mut pipeline) = world
        .get_resource::<CameraRenderers>()
        .and_then(|renderers| renderers.kind_pipeline(kind).cloned())
        .or_else(|| {
            world
                .get_resource::<AcaciaRenderPipeline>()
                .map(|live| AcaciaRenderPipeline::clone(&live))
        })
    else {
        return Err(RenderConfigError::MissingPipeline);
    };
    let dropped = merge_through_registry(world, config, &mut pipeline)?;
    if world.get_resource::<CameraRenderers>().is_none() {
        world.insert_resource(CameraRenderers::default());
    }
    world.resource_mut::<CameraRenderers>().insert(renderer, pipeline);
    Ok(dropped)
}

fn merge_through_registry(
    world: &World,
    config: &AcaciaRendererConfig,
    pipeline: &mut AcaciaRenderPipeline,
) -> Result<Vec<String>, RenderConfigError> {
    match world.get_resource::<RenderFeatureConstructorRegistry>() {
        Some(registry) => merge_pipeline_config_into(config, pipeline, |id, settings, context| {
            registry
                .construct(id, settings, context)
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)
        }),
        None => Err(RenderConfigError::MissingConstructorRegistry),
    }
}

#[cfg(test)]
#[path = "../tests/config/registry/mod.rs"]
mod tests;
