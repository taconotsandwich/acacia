//! The shadow feature's settings, the shadow configuration a 3D renderer
//! applies to the world from them with the world's `Shadows` options laid
//! over them, and the configuration each output draws with once its
//! camera's overrides are laid over those.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use acacia_binary::{Table, Value};
use acacia_core::{Entity, SettingBlock, SettingSchema};
use acacia_ecs::{Resource, World};
use acacia_light3d::Shadows;
use acacia_light3d::shadow::{ShadowConfig, ShadowFilter, ShadowQuality};
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{
    enum_field, f32_field, setting_enum, setting_f32, setting_u32, settings_block, u32_field,
};
use acacia_render::{AcaciaRenderer, AcaciaRendererConfig, CameraRenderers, CameraSourceKind, CurrentRenderView};

use acacia_gpu::GpuDevice;

use crate::draw::MaterialBindGroupStore;

pub(super) const SHADOW: &str = "acacia::shadow";

/// The shadow settings of the renderer `Camera3D` cameras draw with by
/// default, as it saved them: the world's shadow configuration and each
/// output's are resolved from them.
#[derive(Default)]
pub(crate) struct RendererShadowSettings(Table);

impl Resource for RendererShadowSettings {}

/// The schema of the shadow feature's settings, built once for every
/// output that resolves them. A setting a renderer leaves unset takes the
/// default of its `quality` rather than the schema's.
static SETTINGS_SCHEMA: LazyLock<Arc<SettingSchema>> = LazyLock::new(|| {
    let schema = SettingSchema::new(
        SHADOW.to_owned(),
        vec![
            u32_field("atlas_size", 2048, 1, None),
            u32_field("cascade_count", 4, 1, Some(acacia_light3d::shadow::MAX_CASCADES as u32)),
            f32_field("max_distance", 100.0, Some(f32::from_bits(1)), None),
            f32_field("depth_bias", 0.005, Some(0.0), None),
            f32_field("slope_bias", 1.5, Some(0.0), None),
            f32_field("normal_bias", 0.02, Some(0.0), None),
            enum_field("filter", 1, &["Hard", "Pcf", "Pcss"]),
            f32_field("cascade_split_lambda", 0.5, Some(0.0), Some(1.0)),
            enum_field("quality", 1, &["Low", "Medium", "High", "Ultra"]),
        ],
    );
    Arc::new(schema.expect("shadow settings schema"))
});

/// The schema of the shadow feature's settings.
pub(super) fn settings_schema() -> &'static Arc<SettingSchema> {
    &SETTINGS_SCHEMA
}

/// The refused camera shadow overrides already logged, each by the camera
/// whose output refused it and the message, so one is logged once rather
/// than for every output of every frame.
#[derive(Default)]
pub(super) struct LoggedShadowOverrides(pub(super) HashSet<(Option<Entity>, String)>);

impl Resource for LoggedShadowOverrides {}

/// Log `message` about the current output camera's shadow overrides, unless
/// it was logged for that camera before.
fn warn_once_for_camera(world: &mut World, message: String) {
    let camera = world.get_resource::<CurrentRenderView>().and_then(|view| view.entity);
    let mut logged = world.remove_resource::<LoggedShadowOverrides>().unwrap_or_default();
    if logged.0.insert((camera, message.clone())) {
        tracing::warn!("{message}");
    }
    world.insert_resource(logged);
}

/// The shadow configuration `settings` describe: each setting they set,
/// and the default of their quality for each they leave unset.
pub(crate) fn shadow_config(settings: &SettingBlock) -> Result<ShadowConfig, FeatureSettingError> {
    let quality = match setting_enum(settings, "quality")? {
        0 => ShadowQuality::Low,
        2 => ShadowQuality::High,
        3 => ShadowQuality::Ultra,
        _ => ShadowQuality::Medium,
    };
    let defaults = quality_defaults(quality);
    let set = |name: &str| settings.get(name).is_ok_and(|value| value.overrides);
    let u32_or = |name: &str, default: u32| -> Result<u32, FeatureSettingError> {
        if set(name) {
            setting_u32(settings, name)
        } else {
            Ok(default)
        }
    };
    let f32_or = |name: &str, default: f32| -> Result<f32, FeatureSettingError> {
        if set(name) {
            setting_f32(settings, name)
        } else {
            Ok(default)
        }
    };
    let filter = if set("filter") {
        match setting_enum(settings, "filter")? {
            0 => ShadowFilter::Hard,
            2 => ShadowFilter::Pcss,
            _ => ShadowFilter::Pcf,
        }
    } else {
        defaults.filter
    };
    Ok(ShadowConfig {
        quality,
        cascade_count: u32_or("cascade_count", defaults.cascade_count)?,
        atlas_size: u32_or("atlas_size", defaults.atlas_size)?,
        max_distance: f32_or("max_distance", defaults.max_distance)?,
        depth_bias: f32_or("depth_bias", defaults.depth_bias)?,
        slope_bias: f32_or("slope_bias", defaults.slope_bias)?,
        normal_bias: f32_or("normal_bias", defaults.normal_bias)?,
        filter,
        cascade_split_lambda: f32_or("cascade_split_lambda", defaults.cascade_split_lambda)?,
    })
}

fn quality_defaults(quality: ShadowQuality) -> ShadowConfig {
    let mut config = ShadowConfig {
        quality,
        ..ShadowConfig::default()
    };
    let (cascade_count, atlas_size, max_distance) = match quality {
        ShadowQuality::Low => (1, 1024, 250.0),
        ShadowQuality::Medium => (config.cascade_count, config.atlas_size, config.max_distance),
        ShadowQuality::High => (3, 4096, 1500.0),
        ShadowQuality::Ultra => (4, 8192, 2500.0),
    };
    config.cascade_count = cascade_count;
    config.atlas_size = atlas_size;
    config.max_distance = max_distance;
    config
}

/// Apply the shadows of `config`, a 3D renderer, to `world`: the
/// configuration of its enabled shadow feature, with the world's shadow
/// options laid over it, becomes the world's, and the
/// GPU resources of the material passes built from it are built again. A
/// renderer that names no shadow feature leaves the world's shadows as they
/// are while the 3D pipeline still draws the shadow pass; once the pipeline
/// draws none, as when the renderer turns it off or replaces a pipeline
/// without it, the world's shadow configuration is removed, so no light
/// takes a shadow slot and nothing samples an atlas the frame left undrawn.
pub(crate) fn apply_shadow_settings(world: &mut World, config: &AcaciaRendererConfig) {
    let Some(feature) = config
        .features
        .iter()
        .find(|feature| feature.id == SHADOW && feature.enabled)
    else {
        if !draws_shadows(world) {
            world.remove_resource::<ShadowConfig>();
            world.remove_resource::<RendererShadowSettings>();
        }
        return;
    };
    let shadow = match world_shadow_config(world, &[&feature.settings, &options_settings(world)]) {
        Ok(shadow) => shadow,
        Err(error) => {
            tracing::error!("renderer shadow settings: {error}");
            return;
        }
    };
    world.insert_resource(RendererShadowSettings(feature.settings.clone()));
    world.insert_resource(shadow);
    rebuild_pipelines(world);
}

/// The shadow configuration the current output draws with: the renderer's
/// shadow settings with the world's shadow options and then its camera's
/// overrides of them laid over, in the
/// settings each output fits its cascades and uploads its uniforms with
/// (max distance, cascade split, depth and normal bias, filter). The atlas
/// size, cascade count and slope bias size the shadow maps and depth
/// pipelines every output of the frame shares, so they stay the world's.
/// `None` while the world draws no shadows. An override the schema refuses
/// is logged once for each camera.
pub(crate) fn output_shadow_config(world: &mut World) -> Option<ShadowConfig> {
    let frame = world.get_resource::<ShadowConfig>()?.clone();
    let (camera, refused) = camera_shadow_settings(world);
    for message in refused {
        warn_once_for_camera(world, message);
    }
    let Some(camera) = camera else {
        return Some(frame);
    };
    match resolve(&[&renderer_settings(world), &options_settings(world), &camera]) {
        Ok(output) => Some(ShadowConfig {
            max_distance: output.max_distance,
            depth_bias: output.depth_bias,
            normal_bias: output.normal_bias,
            filter: output.filter,
            cascade_split_lambda: output.cascade_split_lambda,
            ..frame
        }),
        Err(error) => {
            warn_once_for_camera(world, format!("camera shadow overrides skipped: {error}"));
            Some(frame)
        }
    }
}

/// The current output camera's overrides of the shadow settings, as a
/// settings table, or `None` when it overrides none, and a message for each
/// override that has no settings value.
fn camera_shadow_settings(world: &World) -> (Option<Table>, Vec<String>) {
    let Some(overrides) = acacia_render::engine::current_camera_render_overrides(world) else {
        return (None, Vec::new());
    };
    let mut table = Table::new();
    let mut refused = Vec::new();
    for field in &settings_schema().fields {
        let Some(value) = overrides.feature_setting(SHADOW, &field.name) else {
            continue;
        };
        match acacia_render::engine::setting_value_to_binary_value(value) {
            Ok(value) => {
                table.insert(field.name.clone(), value);
            }
            Err(error) => refused.push(format!("camera shadow override {} skipped: {error}", field.name)),
        }
    }
    ((!table.is_empty()).then_some(table), refused)
}

/// The shadow configuration of the settings of `layers`, each later
/// layer's settings in place of the earlier ones'.
fn resolve(layers: &[&Table]) -> Result<ShadowConfig, FeatureSettingError> {
    let mut settings = Table::new();
    for layer in layers {
        settings.extend(layer.iter().map(|(key, value)| (key.clone(), value.clone())));
    }
    settings_block(settings_schema(), &settings).and_then(|settings| shadow_config(&settings))
}

/// The world's shadow configuration of the settings of `layers`: an atlas
/// past the widest texture the world's device draws is drawn that wide, so
/// the cascade, spot and point tiles cut from it fit the device too. Logs
/// an atlas it lowers.
fn world_shadow_config(world: &World, layers: &[&Table]) -> Result<ShadowConfig, FeatureSettingError> {
    let config = resolve(layers)?;
    let max_dimension = world
        .get_resource::<GpuDevice>()
        .map_or(u32::MAX, |gpu| gpu.limits().max_texture_dimension_2d);
    let asked = config.atlas_size;
    let config = fit_atlas_size(config, max_dimension);
    if config.atlas_size < asked {
        tracing::warn!(
            "the device draws textures {max_dimension} texels wide at most, so the {asked} texel shadow atlas is \
             drawn {} wide",
            config.atlas_size
        );
    }
    Ok(config)
}

/// `config` with its atlas no wider than `max_dimension` texels.
pub(super) fn fit_atlas_size(config: ShadowConfig, max_dimension: u32) -> ShadowConfig {
    ShadowConfig {
        atlas_size: config.atlas_size.min(max_dimension.max(1)),
        ..config
    }
}

/// The shadow settings of the renderer `Camera3D` cameras draw with, or none
/// when it names no shadow feature.
fn renderer_settings(world: &World) -> Table {
    world
        .get_resource::<RendererShadowSettings>()
        .map(|settings| settings.0.clone())
        .unwrap_or_default()
}

/// The world's shadow options as shadow settings: each option a game set.
fn options_settings(world: &World) -> Table {
    let mut settings = Table::new();
    let Some(shadows) = world.get_resource::<Shadows>().map(|shadows| *shadows) else {
        return settings;
    };
    if let Some(quality) = shadows.quality() {
        let index = match quality {
            ShadowQuality::Low => 0,
            ShadowQuality::Medium => 1,
            ShadowQuality::High => 2,
            ShadowQuality::Ultra => 3,
        };
        settings.insert("quality".to_owned(), Value::Integer(index));
    }
    if let Some(atlas_size) = shadows.atlas_size() {
        settings.insert("atlas_size".to_owned(), Value::Integer(atlas_size.into()));
    }
    if let Some(cascade_count) = shadows.cascade_count() {
        settings.insert("cascade_count".to_owned(), Value::Integer(cascade_count.into()));
    }
    if let Some(filter) = shadows.filter() {
        let index = match filter {
            ShadowFilter::Hard => 0,
            ShadowFilter::Pcf => 1,
            ShadowFilter::Pcss => 2,
        };
        settings.insert("filter".to_owned(), Value::Integer(index));
    }
    settings
}

/// The shadow options the world's shadow configuration was last built with.
#[derive(Default)]
struct AppliedShadowOptions(Shadows);

impl Resource for AppliedShadowOptions {}

/// Build the world's shadow configuration again once the shadow options
/// changed, from the renderer's shadow settings with the options laid over
/// them, and the material passes' GPU resources with it when it differs, so
/// a change takes effect from the start of the frame after it was set. A
/// world that draws no shadows keeps none.
pub(crate) fn apply_shadow_options(world: &mut World) {
    let Some(options) = world.get_resource::<Shadows>().map(|shadows| *shadows) else {
        return;
    };
    let applied = world
        .get_resource::<AppliedShadowOptions>()
        .map(|applied| applied.0)
        .unwrap_or_default();
    if applied == options {
        return;
    }
    world.insert_resource(AppliedShadowOptions(options));
    let Some(current) = world.get_resource::<ShadowConfig>().map(|config| config.clone()) else {
        return;
    };
    match world_shadow_config(world, &[&renderer_settings(world), &options_settings(world)]) {
        Ok(shadow) if shadow != current => {
            world.insert_resource(shadow);
            rebuild_pipelines(world);
        }
        Ok(_) => {}
        Err(error) => tracing::error!("shadow options left the shadows as they were: {error}"),
    }
}

/// Whether the pipeline `Camera3D` cameras draw with, the kind's own or
/// else the live one, draws the shadow pass.
fn draws_shadows(world: &World) -> bool {
    let draws = |pipeline: &AcaciaRenderer| {
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == SHADOW && feature.enabled)
    };
    if let Some(renderers) = world.get_resource::<CameraRenderers>()
        && let Some(pipeline) = renderers.kind_renderer(CameraSourceKind::Camera3D)
    {
        return draws(pipeline);
    }
    world
        .get_resource::<AcaciaRenderer>()
        .is_some_and(|pipeline| draws(&pipeline))
}

/// Build the GPU resources of the 3D material passes again for the
/// world's shadow configuration, the way the plugin builds them, in a world
/// with a device. The material bind groups made against the layouts they
/// replace are dropped.
fn rebuild_pipelines(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    crate::UnlitPlugin::init_gpu(world);
    world.insert_resource(MaterialBindGroupStore::new());
}
