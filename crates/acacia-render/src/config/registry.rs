//! Plugin-populated registry of render-feature constructors and the shared apply
//! path that merges a compiled [`AcaciaRendererConfig`] through it.
//!
//! The concrete `AcaciaRenderFeature` implementations live in packages downstream of
//! `acacia-render`, so this crate cannot name their constructors. Instead each
//! render package registers, during its plugin build, the descriptor and the
//! constructor of every feature it owns into the world's
//! [`RenderFeatureConstructorRegistry`]. What an
//! authored pipeline can construct then always matches the compiled package
//! composition, and every player type applies the baked config through the single
//! [`apply_authored_pipeline`] path rather than a per-crate builder.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_binary::Table;
use acacia_core::SettingSchema;
use acacia_ecs::{Resource, World};

use crate::material::MaterialPassTag;
use crate::pipeline::log_registered_after_assembly;
use crate::{AcaciaRenderer, CameraSourceKind, NativeRenderFeature};

use super::{
    AcaciaRendererConfig, FeatureSettingError, RenderConfigError, RenderFeatureDescriptor, RenderFeatureDiagnostic,
    merge_pipeline_config_into,
};

/// Constructs a concrete [`AcaciaRenderFeature`] for the camera kind of the
/// renderer it is being applied in. Its settings reach it afterwards through
/// [`AcaciaRenderFeature::apply_settings`].
type FeatureConstructor = Box<
    dyn Fn(CameraSourceKind) -> Result<Box<dyn NativeRenderFeature>, Box<dyn std::error::Error + Send + Sync>>
        + Send
        + Sync,
>;

struct RegisteredFeature {
    descriptor: RenderFeatureDescriptor,
    constructor: FeatureConstructor,
}

/// World resource holding every render feature the packages registered, each
/// with its [`RenderFeatureDescriptor`] and its constructor, and the schema
/// of each camera kind's renderer settings. Render packages fill it during
/// their plugin build; [`apply_authored_pipeline`] and assembly construct
/// from it, and the renderer compiler checks authored renderers against it.
#[derive(Default)]
pub struct RenderFeatureConstructorRegistry {
    features: HashMap<&'static str, RegisteredFeature>,
    renderer_settings: HashMap<CameraSourceKind, Arc<SettingSchema>>,
    drawn_pass_tags: HashMap<CameraSourceKind, Vec<MaterialPassTag>>,
    assembled: bool,
}

impl Resource for RenderFeatureConstructorRegistry {}

impl RenderFeatureConstructorRegistry {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert an empty registry into `world` if one is not already present and
    /// return a mutable reference to it, so a plugin can register its
    /// constructors without clobbering the entries other packages added.
    pub fn ensure_in(world: &mut World) -> acacia_ecs::MutRef<'_, Self> {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::new());
        }
        world
            .get_resource_mut::<Self>()
            .expect("registry inserted above must be present")
    }

    /// Register the feature `descriptor` declares with its constructor,
    /// replacing any feature registered under the same id. A feature
    /// registered once the renderers were assembled is logged as
    /// [`RenderConfigError::RegisteredAfterAssembly`]: the renderers draw
    /// without it until they are assembled again.
    pub fn register(
        &mut self,
        descriptor: RenderFeatureDescriptor,
        constructor: impl Fn(
            CameraSourceKind,
        ) -> Result<Box<dyn NativeRenderFeature>, Box<dyn std::error::Error + Send + Sync>>
        + Send
        + Sync
        + 'static,
    ) {
        if self.assembled {
            log_registered_after_assembly(descriptor.id().to_owned());
        }
        self.features.insert(
            descriptor.id(),
            RegisteredFeature {
                descriptor,
                constructor: Box::new(constructor),
            },
        );
    }

    /// Register the feature `construct` makes for every camera kind in
    /// `kinds`, authored as an asset of type `asset_type`, as
    /// [`RenderFeatureDescriptor::from_feature`] describes it, and blended by
    /// the zone override `zone` if one is given, which it must accept
    /// ([`RenderFeatureDescriptor::with_zone_override`]).
    pub fn register_feature<F: NativeRenderFeature>(
        &mut self,
        construct: fn() -> F,
        asset_type: &'static str,
        kinds: &[CameraSourceKind],
        zone: Option<&SettingSchema>,
    ) -> Result<(), FeatureSettingError> {
        let descriptor = RenderFeatureDescriptor::from_feature(&construct(), asset_type).with_kinds(kinds);
        let descriptor = match zone {
            Some(zone) => descriptor.with_zone_override(zone)?,
            None => descriptor,
        };
        self.register(descriptor, move |_kind| Ok(Box::new(construct())));
        Ok(())
    }

    /// Describe the renderer settings of camera kind `kind` with `schema`,
    /// replacing the schema it had. The package that draws the kind's
    /// cameras describes them, so a composition draws the kinds described.
    pub fn register_renderer_settings(&mut self, kind: CameraSourceKind, schema: SettingSchema) {
        self.renderer_settings.insert(kind, Arc::new(schema));
    }

    /// Declare custom [`MaterialPassTag`]s drawn by the plugin-assembled
    /// default renderer of `kind` cameras.
    pub fn register_drawn_pass_tags(
        &mut self,
        kind: CameraSourceKind,
        tags: impl IntoIterator<Item = MaterialPassTag>,
    ) {
        let entry = self.drawn_pass_tags.entry(kind).or_default();
        for tag in tags {
            if !entry.contains(&tag) {
                entry.push(tag);
            }
        }
    }

    /// Custom [`MaterialPassTag`]s registered directly for the default
    /// renderer of `kind` cameras.
    #[must_use]
    pub fn drawn_pass_tags(&self, kind: CameraSourceKind) -> &[MaterialPassTag] {
        self.drawn_pass_tags.get(&kind).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Whether the plugin-assembled default renderer of `kind` draws `tag`,
    /// either as a built-in tag or through
    /// [`register_drawn_pass_tags`](Self::register_drawn_pass_tags).
    #[must_use]
    pub fn kind_draws_pass_tag(&self, kind: CameraSourceKind, tag: &MaterialPassTag) -> bool {
        tag.is_built_in() || self.drawn_pass_tags(kind).contains(tag)
    }

    /// Whether the baked renderer `config` draws `tag`, either as a built-in
    /// tag, through its declared `drawn_pass_tags`, or through any of its
    /// enabled features whose descriptor declares `tag`.
    #[must_use]
    pub fn config_draws_pass_tag(&self, config: &AcaciaRendererConfig, tag: &MaterialPassTag) -> bool {
        if tag.is_built_in() || config.drawn_pass_tags.contains(tag) {
            return true;
        }
        config.features.iter().filter(|feature| feature.enabled).any(|feature| {
            self.descriptor(&feature.id)
                .is_some_and(|descriptor| descriptor.drawn_pass_tags().contains(tag))
        })
    }

    /// Record that the renderers were assembled from this registry.
    pub(super) fn mark_assembled(&mut self) {
        self.assembled = true;
    }

    /// Whether a feature is registered under `id`.
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.features.contains_key(id)
    }

    /// The descriptor of the feature registered under `id`.
    #[must_use]
    pub fn descriptor(&self, id: &str) -> Option<&RenderFeatureDescriptor> {
        self.features.get(id).map(|feature| &feature.descriptor)
    }

    /// The descriptor of the feature an asset of type `asset_type` authors.
    /// The type of a feature a project defines may carry its namespace in
    /// front of its name.
    #[must_use]
    pub fn descriptor_for_asset_type(&self, asset_type: &str) -> Option<&RenderFeatureDescriptor> {
        let name = asset_type.rsplit('.').next().unwrap_or(asset_type);
        self.features
            .values()
            .map(|feature| &feature.descriptor)
            .find(|descriptor| [asset_type, name].contains(&descriptor.asset_type()))
    }

    /// Every registered feature's descriptor, by id.
    pub fn descriptors(&self) -> Vec<&RenderFeatureDescriptor> {
        let mut descriptors: Vec<_> = self.features.values().map(|feature| &feature.descriptor).collect();
        descriptors.sort_unstable_by_key(|descriptor| descriptor.id());
        descriptors
    }

    /// The schema of camera kind `kind`'s renderer settings, if it has one.
    #[must_use]
    pub fn renderer_settings(&self, kind: CameraSourceKind) -> Option<&Arc<SettingSchema>> {
        self.renderer_settings.get(&kind)
    }

    /// Construct the feature for `id` for a renderer of camera kind `kind`
    /// and apply `settings`, read against its schema, or error if no package
    /// registered it or the settings are refused.
    pub fn construct(
        &self,
        id: &str,
        settings: &Table,
        kind: CameraSourceKind,
    ) -> Result<Box<dyn NativeRenderFeature>, RenderConfigError> {
        let Some(feature) = self.features.get(id) else {
            return Err(RenderConfigError::UnknownFeatureId { id: id.to_owned() });
        };
        let invalid = |source| RenderConfigError::InvalidFeatureSettings {
            reference: id.to_owned(),
            source,
        };
        let block = feature.descriptor.settings_block(settings).map_err(invalid)?;
        let mut constructed =
            (feature.constructor)(kind).map_err(|source| RenderConfigError::FeatureConstructorFailed {
                id: id.to_owned(),
                source,
            })?;
        constructed.apply_settings(&block).map_err(invalid)?;
        Ok(constructed)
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
    merge_pipeline_config_into(config, pipeline, registry)
}

#[cfg(test)]
#[path = "../tests/config/registry/mod.rs"]
mod tests;
