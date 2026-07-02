use acacia_ecs::World;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
use acacia_material::{
    DefaultMaterialBindGroups, MaterialBindGroupStore, ShadowDepthPipelineRes, SkyboxCubemapConfig,
};
use acacia_render::shadow::{ShadowConfig, ShadowUniformBuffer};
use acacia_render::{
    IndirectDrawBuffer, PipelineConfig, RenderFeature, RenderPipeline, RenderTargetSettings,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

use super::builder::{build_pipeline_from_config, is_initial_native_feature};
use super::builtin_feature;

fn rebuild_shadow_depth_pipeline(world: &mut World, shadow_config: &ShadowConfig) {
    let Some(model_bg_layout) = world
        .get_resource::<ShadowDepthPipelineRes>()
        .map(|pipeline| pipeline.model_bg_layout)
    else {
        return;
    };

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
    {
        return;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap();

    let shadow_depth_pipeline = ShadowDepthPipelineRes::new(
        &gpu,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        shadow_config,
    );

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    let shadow_uniform_handle = shadow_depth_pipeline.shadow_uniform_buffer;
    world.insert_resource(shadow_depth_pipeline);
    world.insert_resource(ShadowUniformBuffer {
        buffer: shadow_uniform_handle,
    });
}

fn rebuild_material_pipeline_resources(world: &mut World, target_settings: &RenderTargetSettings) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
    {
        return;
    }

    let shadow_config = world
        .get_resource::<ShadowConfig>()
        .cloned()
        .unwrap_or_default();

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();

    let init = acacia_material::init_gpu_pipeline_resources(
        &gpu,
        &mut buffers,
        &mut textures,
        &mut bind_groups,
        &mut samplers,
        &shadow_config,
        target_settings,
    );
    let default_materials = DefaultMaterialBindGroups {
        unlit: init.default_material_bg,
        lit: init.default_lit_material_bg,
        pbr: init.default_pbr_material_bg,
        stylized: init.default_stylized_material_bg,
        unlit_layout: init.material_bg_layout,
        lit_layout: init.lit_material_bg_layout,
        pbr_layout: init.pbr_material_bg_layout,
        stylized_layout: init.stylized_material_bg_layout,
        model_layout: init.model_bg_layout,
        white_texture: init.white_fallback_texture,
        material_sampler: init.material_sampler,
    };

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(textures);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);
    world.insert_resource(init.camera_ub);
    world.insert_resource(init.unlit_pipeline);
    world.insert_resource(init.lit_pipeline);
    world.insert_resource(init.fullscreen_pipeline);
    world.insert_resource(init.draw_lists);
    world.insert_resource(init.light_buffer);
    world.insert_resource(init.instance_gpu_buffer);
    world.insert_resource(init.pbr_pipeline);
    world.insert_resource(init.stylized_pipeline);
    world.insert_resource(init.deferred_lighting_pipeline);
    world.insert_resource(init.shadow_depth_pipeline);
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(default_materials);
}

/// Replace the native render pipeline from a TOML `PipelineConfig`.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(config_ptr, config_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("render pipeline config is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let config = match PipelineConfig::from_toml(config_str) {
        Ok(config) => config,
        Err(err) => {
            set_last_error(&format!("invalid render pipeline config: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    let built = match build_pipeline_from_config(&config) {
        Ok(built) => built,
        Err(err) => {
            set_last_error(&err);
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if let Some(shadow_config) = built.shadow_config {
            rebuild_shadow_depth_pipeline(world, &shadow_config);
            world.insert_resource(shadow_config);
        } else {
            world.remove_resource::<ShadowConfig>();
        }
        if let Some(indirect_config) = built.indirect_draw_config {
            if let Some(indirect) = world.get_resource_mut::<IndirectDrawBuffer>() {
                indirect.set_config(indirect_config);
            } else {
                world.insert_resource(IndirectDrawBuffer::with_config(indirect_config));
            }
        } else {
            world.remove_resource::<IndirectDrawBuffer>();
        }
        // The cubemap itself is built by the load_skybox_cubemap PreRender
        // system, which also tears the skybox down when the config goes away.
        if let Some(skybox_config) = built.skybox_config {
            world.insert_resource(skybox_config);
        } else {
            world.remove_resource::<SkyboxCubemapConfig>();
        }
        rebuild_material_pipeline_resources(world, &built.target_settings);
        world.insert_resource(built.target_settings);
        // The config vocabulary only covers the built-in features; anything
        // a plugin registered directly (terrain, tilemap, ...) would be
        // silently dropped by the wholesale replace, so carry those entries
        // over in their original relative order.
        let mut pipeline = built.pipeline;
        if let Some(previous) = world.remove_resource::<RenderPipeline>() {
            for (feature, enabled) in previous.into_features() {
                if !is_initial_native_feature(feature.id()) {
                    pipeline.add_feature_enabled(feature, enabled);
                }
            }
        }
        world.insert_resource(pipeline);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Authored rendering paths that the additive merge understands. Mirrors the
/// managed `AcaciaRenderingPath` enum (0=Forward, 1=ForwardPlus, 2=Deferred).
const RENDERING_PATH_FORWARD: i64 = 0;
const RENDERING_PATH_FORWARD_PLUS: i64 = 1;
const RENDERING_PATH_DEFERRED: i64 = 2;

/// Canonical pipeline ordering rank for a builtin feature id. Lower ranks sort
/// earlier. Derived from the same ordering knowledge `validate_initial_arp_order`
/// encodes (shadow/lighting before opaque; opaque before skybox/transparent;
/// bloom and the other post-process passes before tonemap; tonemap before the
/// UI passes; UI before composite). Plugin-defined ids that are not authorable
/// (`acacia::*_gpu_cull`, `acacia::terrain_*`) are intentionally absent: the
/// merge never inserts them, it only preserves the ones the plugins placed.
///
/// Returns `None` for ids with no canonical home, which makes an *insert* of
/// such an id a loud error rather than a silent append.
pub(super) fn canonical_feature_rank(id: &str) -> Option<u32> {
    let rank = match id {
        "acacia::shadow_csm" => 10,
        "acacia::forward_plus_lighting" => 20,
        "acacia::gbuffer" => 30,
        "acacia::deferred_lighting" => 40,
        "acacia::decals" => 50,
        "acacia::ssao" => 60,
        "acacia::opaque_unlit" => 70,
        "acacia::skybox" => 80,
        "acacia::transparent" => 90,
        "acacia::depth_copy" => 100,
        "acacia::ssr" => 110,
        "acacia::volumetric" => 120,
        "acacia::bloom" => 130,
        "acacia::color_grading" => 140,
        "acacia::tonemap" => 150,
        "acacia::anti_aliasing" => 160,
        "acacia::ui_world_space" => 170,
        "acacia::ui_screen_camera" => 180,
        "acacia::ui_overlay" => 190,
        "acacia::composite" => 200,
        _ => return None,
    };
    Some(rank)
}

/// Compute the insertion index for an absent authored feature so that it lands
/// at its canonical position relative to the features already in the pipeline.
///
/// `existing_ids` is the live pipeline's feature ids in order. The new feature is
/// placed before the first existing feature whose canonical rank is strictly
/// greater than the new feature's rank. Features the canonical table does not
/// know (e.g. plugin-only `acacia::lit_gpu_cull`) act as "rank +inf" anchors:
/// they never pull the insertion point earlier, so plugin features keep their
/// relative order. When every existing feature ranks lower (or is unknown and
/// thus skipped), the feature appends at the end.
pub(super) fn canonical_insert_index(existing_ids: &[&str], new_rank: u32) -> usize {
    for (index, id) in existing_ids.iter().enumerate() {
        if let Some(rank) = canonical_feature_rank(id) {
            if rank > new_rank {
                return index;
            }
        }
    }
    existing_ids.len()
}

/// Validate the authored `rendering_path` against the plugin-assembled baseline.
///
/// The runtime pipeline is always the deferred(+unlit) shape the plugins build;
/// `rendering_path` selection is not yet wired to actually reshape it. So any
/// authored path other than Deferred is a loud, visible mismatch rather than a
/// silent ignore.
fn validate_rendering_path(
    rendering_path: Option<i64>,
    pipeline: &RenderPipeline,
) -> Result<(), String> {
    let Some(path) = rendering_path else {
        return Ok(());
    };

    let info = pipeline.feature_info();
    let baseline_is_deferred = info.iter().any(|f| f.id == "acacia::gbuffer")
        && info.iter().any(|f| f.id == "acacia::deferred_lighting");
    let baseline_label = if baseline_is_deferred {
        "deferred"
    } else {
        "forward"
    };

    let path_matches = match path {
        RENDERING_PATH_DEFERRED => baseline_is_deferred,
        RENDERING_PATH_FORWARD | RENDERING_PATH_FORWARD_PLUS => !baseline_is_deferred,
        _ => false,
    };

    if path_matches {
        Ok(())
    } else {
        let path_label = match path {
            RENDERING_PATH_FORWARD => "Forward".to_string(),
            RENDERING_PATH_FORWARD_PLUS => "ForwardPlus".to_string(),
            RENDERING_PATH_DEFERRED => "Deferred".to_string(),
            other => format!("rendering_path={other}"),
        };
        Err(format!(
            "authored renderer rendering_path '{path_label}' does not match the plugin-assembled \
             baseline ('{baseline_label}'); rendering-path selection is not yet wired, so the \
             baseline shape cannot be reselected. Set the renderer asset's rendering_path to match \
             the baseline."
        ))
    }
}

/// One resolved merge step, fully validated before any mutation occurs.
enum MergeOp {
    /// Replace the feature already present at `id` (authored config wins).
    Replace {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
    },
    /// Insert an absent feature; its index is recomputed at apply time against
    /// the by-then-current pipeline so earlier inserts shift it correctly.
    Insert {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
        rank: u32,
    },
}

/// Resolve the authored config into an ordered list of merge operations without
/// touching the pipeline. Every fallible step (rendering-path validation,
/// builtin-factory construction, canonical-position lookup) runs here, so a
/// returned `Ok` guarantees the subsequent apply cannot fail partway and corrupt
/// the live pipeline. Author-first additive semantics:
///   * Plugin-registered features are preserved untouched -- never removed,
///     never reordered relative to each other.
///   * An authored feature already present: rebuilt from the authored settings
///     via the builtin factory and replaced in place (same index).
///   * An authored feature absent but known to the factory and with a canonical
///     position: constructed and inserted there.
///   * An authored feature id the factory does not know, or with no canonical
///     home: loud error.
///   * `rendering_path` mismatch with the baseline: loud error.
fn plan_authored_merge(
    config: &PipelineConfig,
    pipeline: &RenderPipeline,
) -> Result<Vec<MergeOp>, String> {
    validate_rendering_path(config.rendering_path, pipeline)?;

    let present_ids: Vec<String> = pipeline
        .feature_info()
        .iter()
        .map(|f| f.id.to_string())
        .collect();

    let mut ops = Vec::with_capacity(config.features.len());
    for feature_config in &config.features {
        let id = feature_config.id.as_str();
        let feature = builtin_feature(id, &feature_config.settings).map_err(|err| {
            format!("authored renderer references {err}; it cannot be merged into the pipeline")
        })?;

        if present_ids.iter().any(|existing| existing == id) {
            ops.push(MergeOp::Replace {
                id: id.to_string(),
                feature,
                enabled: feature_config.enabled,
            });
        } else {
            let Some(rank) = canonical_feature_rank(id) else {
                return Err(format!(
                    "authored render feature \"{id}\" has no canonical pipeline position and \
                     cannot be inserted by the startup merge"
                ));
            };
            ops.push(MergeOp::Insert {
                id: id.to_string(),
                feature,
                enabled: feature_config.enabled,
                rank,
            });
        }
    }

    Ok(ops)
}

/// Apply pre-validated merge operations to the live pipeline. Infallible by
/// construction: every operation was resolved by [`plan_authored_merge`].
fn apply_authored_merge(ops: Vec<MergeOp>, pipeline: &mut RenderPipeline) {
    for op in ops {
        match op {
            MergeOp::Replace {
                id,
                feature,
                enabled,
            } => {
                let index = pipeline
                    .feature_info()
                    .iter()
                    .position(|f| f.id == id)
                    .expect("planned Replace target must still be present");
                pipeline.remove_feature(&id);
                pipeline.insert_feature(index, feature);
                pipeline.set_feature_enabled(&id, enabled);
            }
            MergeOp::Insert {
                id,
                feature,
                enabled,
                rank,
            } => {
                let existing_ids: Vec<&str> =
                    pipeline.feature_info().iter().map(|f| f.id).collect();
                let index = canonical_insert_index(&existing_ids, rank);
                pipeline.insert_feature(index, feature);
                pipeline.set_feature_enabled(&id, enabled);
            }
        }
    }
}

/// Plan, apply, and re-validate the additive merge. Returns an error (leaving
/// the pipeline untouched) if planning or post-merge validation fails.
fn merge_authored_config_into_pipeline(
    config: &PipelineConfig,
    pipeline: &mut RenderPipeline,
) -> Result<(), String> {
    let ops = plan_authored_merge(config, pipeline)?;
    apply_authored_merge(ops, pipeline);

    if let Err(errors) = pipeline.validate() {
        let message = errors
            .into_iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "render pipeline validation failed after additive merge: {message}"
        ));
    }

    Ok(())
}

/// Merge an authored renderer config additively into the live render pipeline.
///
/// Unlike [`acacia_render_pipeline_apply_config`], which replaces the pipeline
/// wholesale from scratch, this preserves the plugin-assembled baseline and
/// layers the authored renderer asset's features on top: authored configuration
/// wins for features already present, absent-but-known features are inserted at
/// their canonical position, and unknown ids or a `rendering_path` that does not
/// match the baseline are loud errors. Used by the startup merge so an authored
/// post-process feature (e.g. bloom) reaches the live pipeline without dropping
/// the plugin-defined GPU-cull/terrain passes the full replace cannot rebuild.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config_additive(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(config_ptr, config_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("render pipeline config is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let config = match PipelineConfig::from_toml(config_str) {
        Ok(config) => config,
        Err(err) => {
            set_last_error(&format!("invalid render pipeline config: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let Some(pipeline) = world.get_resource_mut::<RenderPipeline>() else {
            set_last_error("no RenderPipeline resource present to merge into");
            return StatusCode::InternalError;
        };
        // The merge plans (and validates) every step before mutating, so a
        // planning error leaves the plugin-assembled baseline untouched.
        match merge_authored_config_into_pipeline(&config, pipeline) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&err);
                StatusCode::InvalidArgument
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
