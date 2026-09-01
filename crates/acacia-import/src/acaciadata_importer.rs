//! Typed `.acaciadata` importer.
//!
//! Authored TOML is read only during import. Every generic typed asset is baked
//! into the runtime binary-value format, while specialized types may use a
//! narrower baked representation.

use std::fs;
use std::path::Path;

#[cfg(feature = "acacia-animation2d")]
use acacia_animation2d::{
    playback_cycle_duration, playback_repeat_duration, PlaybackDirection, StoredAnimationClip2D,
};
#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::clip::{LoopMode as LoopMode3D, RootMotionTrack};
#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::{AnimationCurve, BoneTrack, InterpolationMode, Keyframe, MorphTrack};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use acacia_asset::ImportOutput;
use acacia_asset::{
    read_acaciadata_type_header, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest,
    ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d", test))]
use acacia_core::AssetId;
#[cfg(feature = "acacia-graph")]
use acacia_graph::GraphCompilerRegistry;
#[cfg(feature = "acacia-animation2d")]
use acacia_import_support::sprite_emit::encode_stored;
#[cfg(feature = "acacia-animation3d")]
use glam::{Quat, Vec3};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use serde::Deserialize;

const ACACIADATA_IMPORTER_ALGORITHM: &str = "binary-value-typed-payload-canonical-output";
const MATERIAL_SHADER_TYPE_NAME: &str = "acacia.material.materialshader";
const MATERIAL_SHADER_ACTION: &str = "resolved-shader-reference";
#[cfg(feature = "acacia-animation2d")]
const ANIMATION_CLIP_2D_SCHEMA: &str = "acacia.animation_clip_2d";
#[cfg(feature = "acacia-animation3d")]
const ANIMATION_CLIP_3D_SCHEMA_V1: &str = "acacia.animation_clip_3d.v1";

#[cfg(feature = "acacia-animation2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    repeat_count: u32,
    direction: PlaybackDirection,
    frames: Vec<AnimationClip2DFrame>,
}

#[cfg(feature = "acacia-animation2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DFrame {
    sprite: String,
    duration: f32,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    duration: f32,
    sample_rate: f32,
    #[serde(default = "default_loop_mode_once")]
    loop_mode: LoopMode3D,
    #[serde(default)]
    skeleton: Option<AssetId>,
    #[serde(default)]
    tracks: Vec<AnimationClip3DBoneTrackDocument>,
    #[serde(default)]
    morph_tracks: Vec<AnimationClip3DMorphTrackDocument>,
    #[serde(default)]
    root_motion: Option<AnimationClip3DRootMotionDocument>,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DBoneTrackDocument {
    bone_index: u16,
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
    scales: AnimationCurveDocument<[f32; 3]>,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DMorphTrackDocument {
    target_name: String,
    weights: AnimationCurveDocument<f32>,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DRootMotionDocument {
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationCurveDocument<T> {
    #[serde(default = "default_interpolation_linear")]
    interpolation: InterpolationMode,
    keyframes: Vec<AnimationKeyframeDocument<T>>,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationKeyframeDocument<T> {
    time: f32,
    value: T,
}

#[cfg(feature = "acacia-animation3d")]
fn default_loop_mode_once() -> LoopMode3D {
    LoopMode3D::Once
}

#[cfg(feature = "acacia-animation3d")]
fn default_interpolation_linear() -> InterpolationMode {
    InterpolationMode::Linear
}

#[cfg(feature = "acacia-animation3d")]
fn ensure_finite(value: f32, field: &str, source_path: &str) -> Result<f32, AssetRegistryError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must be finite"
        )))
    }
}

#[cfg(feature = "acacia-animation3d")]
fn vec3_from_array(
    value: [f32; 3],
    field: &str,
    source_path: &str,
) -> Result<Vec3, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"), source_path)?;
    }
    Ok(Vec3::new(value[0], value[1], value[2]))
}

#[cfg(feature = "acacia-animation3d")]
fn quat_from_array(
    value: [f32; 4],
    field: &str,
    source_path: &str,
) -> Result<Quat, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"), source_path)?;
    }
    let quat = Quat::from_xyzw(value[0], value[1], value[2], value[3]);
    if quat.length_squared() <= f32::EPSILON {
        return Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must not be a zero quaternion"
        )));
    }
    Ok(quat.normalize())
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_from_document<T, U>(
    curve: AnimationCurveDocument<T>,
    field: &str,
    source_path: &str,
    mut convert: impl FnMut(T, &str, &str) -> Result<U, AssetRegistryError>,
) -> Result<AnimationCurve<U>, AssetRegistryError>
where
    U: serde::Serialize,
{
    if curve.keyframes.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "{source_path} {field}.keyframes must contain at least one key"
        )));
    }

    let mut keyframes = Vec::with_capacity(curve.keyframes.len());
    for (index, keyframe) in curve.keyframes.into_iter().enumerate() {
        let key_field = format!("{field}.keyframes[{index}]");
        keyframes.push(Keyframe {
            time: ensure_finite(keyframe.time, &format!("{key_field}.time"), source_path)?,
            value: convert(keyframe.value, &format!("{key_field}.value"), source_path)?,
        });
    }
    Ok(AnimationCurve::new(keyframes, curve.interpolation))
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_vec3_from_document(
    curve: AnimationCurveDocument<[f32; 3]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Vec3>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, vec3_from_array)
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_quat_from_document(
    curve: AnimationCurveDocument<[f32; 4]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Quat>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, quat_from_array)
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_f32_from_document(
    curve: AnimationCurveDocument<f32>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<f32>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, |value, field, source_path| {
        ensure_finite(value, field, source_path)
    })
}

pub struct AcaciaDataImporter {
    animation2d_enabled: bool,
    animation3d_enabled: bool,
    /// Domain compilers used to bake authored `type = "Graph"` sources. `Graph`
    /// stays reserved even when this registry is empty: an unmatched domain
    /// fails with an explicit error rather than copying the topology through.
    #[cfg(feature = "acacia-graph")]
    graph_compilers: GraphCompilerRegistry,
}

impl AcaciaDataImporter {
    pub fn for_packages(animation2d_enabled: bool, animation3d_enabled: bool) -> Self {
        Self {
            animation2d_enabled,
            animation3d_enabled,
            #[cfg(feature = "acacia-graph")]
            graph_compilers: GraphCompilerRegistry::new(),
        }
    }

    /// Attach the domain compilers that bake authored `Graph` sources. The
    /// `.acaciadata` envelope always reserves `Graph`; supplying compilers here
    /// selects which domains can actually be compiled to runtime assets.
    #[cfg(feature = "acacia-graph")]
    pub fn with_graph_compilers(mut self, compilers: GraphCompilerRegistry) -> Self {
        self.graph_compilers = compilers;
        self
    }

    fn import_graph(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        #[cfg(feature = "acacia-graph")]
        {
            crate::acaciadata_graph::import_graph(ctx, &self.graph_compilers)
        }
        #[cfg(not(feature = "acacia-graph"))]
        {
            unsupported_typed_acaciadata(ctx, "Graph", "acacia-graph")
        }
    }

    fn import_animation_clip_2d(
        &self,
        ctx: &ImportExecuteRequest,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !self.animation2d_enabled {
            return unsupported_typed_acaciadata(
                ctx,
                "acacia.animation2d.animationclip2d",
                "acacia-animation2d",
            );
        }
        #[cfg(feature = "acacia-animation2d")]
        {
            import_animation_clip_2d(ctx)
        }
        #[cfg(not(feature = "acacia-animation2d"))]
        {
            unsupported_typed_acaciadata(
                ctx,
                "acacia.animation2d.animationclip2d",
                "acacia-animation2d",
            )
        }
    }

    fn import_animation_clip_3d(
        &self,
        ctx: &ImportExecuteRequest,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !self.animation3d_enabled {
            return unsupported_typed_acaciadata(
                ctx,
                "acacia.animation3d.animationclip3d",
                "acacia-animation3d",
            );
        }
        #[cfg(feature = "acacia-animation3d")]
        {
            import_animation_clip_3d(ctx)
        }
        #[cfg(not(feature = "acacia-animation3d"))]
        {
            unsupported_typed_acaciadata(
                ctx,
                "acacia.animation3d.animationclip3d",
                "acacia-animation3d",
            )
        }
    }
}

impl Default for AcaciaDataImporter {
    fn default() -> Self {
        Self::for_packages(
            cfg!(feature = "acacia-animation2d"),
            cfg!(feature = "acacia-animation3d"),
        )
    }
}

impl Importer for AcaciaDataImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            "acacia-core",
            ["acaciadata"],
            ImportStage::Aggregate,
        )
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        analysis::analyze(self, request)
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        match read_acaciadata_type_header(source)?.as_str() {
            "acacia.animation2d.animationclip2d" => self.import_animation_clip_2d(ctx),
            "acacia.animation3d.animationclip3d" => self.import_animation_clip_3d(ctx),
            MATERIAL_SHADER_TYPE_NAME => import_material_shader(ctx),
            "Graph" => self.import_graph(ctx),
            type_name => bake_typed_acaciadata(ctx, type_name.to_string()),
        }
    }
}

fn bake_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
) -> Result<ImportResult, AssetRegistryError> {
    let source = Path::new(ctx.source_path());
    let text = fs::read_to_string(source)?;
    let value = toml::from_str::<acacia_binary::Value>(&text).map_err(|error| {
        AssetRegistryError::Import(format!("failed to parse '{}': {error}", ctx.source_path()))
    })?;
    write_typed_acaciadata(ctx, type_name, value)
}

fn import_material_shader(ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(ctx.source_path())?;
    let mut value = toml::from_str::<acacia_binary::Value>(&text).map_err(|error| {
        AssetRegistryError::Import(format!("failed to parse '{}': {error}", ctx.source_path()))
    })?;
    let reference = material_shader_reference(&value, ctx.source_path())?;
    let shader_id = ctx.resolve_asset_reference(&reference).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "{} shader reference '{reference}' was not resolved during analysis",
            ctx.source_path()
        ))
    })?;
    *value
        .get_mut("shader")
        .expect("validated material shader reference must remain present") =
        shader_id.to_string().into();
    write_typed_acaciadata(ctx, MATERIAL_SHADER_TYPE_NAME.to_string(), value)
}

fn material_shader_reference(
    value: &acacia_binary::Value,
    source_path: &str,
) -> Result<String, AssetRegistryError> {
    value
        .get("shader")
        .and_then(acacia_binary::Value::as_str)
        .filter(|reference| !reference.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{source_path} material shader requires a nonempty string `shader` asset reference"
            ))
        })
}

fn write_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: String,
    value: acacia_binary::Value,
) -> Result<ImportResult, AssetRegistryError> {
    let bytes = acacia_binary::binary_value::encode(&value);
    let output_path_str = ctx.output_path(ctx.asset_id());
    let output_path = Path::new(&output_path_str).to_path_buf();
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&output_path, &bytes)?;
    Ok(ImportResult::single(
        ctx.asset_id(),
        type_name,
        output_path.to_string_lossy().to_string(),
        ctx.asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect(),
    ))
}

fn unsupported_typed_acaciadata(
    ctx: &ImportExecuteRequest,
    type_name: &str,
    package: &str,
) -> Result<ImportResult, AssetRegistryError> {
    Err(AssetRegistryError::Import(format!(
        "{} requires engine package {package} to import {type_name}",
        ctx.source_path()
    )))
}

#[cfg(feature = "acacia-animation2d")]
fn import_animation_clip_2d(
    ctx: &ImportExecuteRequest,
) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(ctx.source_path())?;
    let file: AnimationClip2DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path()))
    })?;
    if file.type_name != <acacia_animation2d::AnimationClip2D as acacia_core::Asset>::TYPE_NAME {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip2D",
            ctx.source_path()
        )));
    }
    if file.schema != ANIMATION_CLIP_2D_SCHEMA {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_2D_SCHEMA}",
            ctx.source_path()
        )));
    }
    if file.frames.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "{} contains no [[frames]] entries",
            ctx.source_path()
        )));
    }
    let mut frame_ids = Vec::with_capacity(file.frames.len());
    let mut frame_durations = Vec::with_capacity(file.frames.len());
    for frame in &file.frames {
        let id = ctx.resolve_asset_reference(&frame.sprite).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{} could not resolve frame reference '{}'",
                ctx.source_path(),
                frame.sprite
            ))
        })?;
        frame_ids.push(id);
        if !(frame.duration.is_finite() && frame.duration > 0.0) {
            return Err(AssetRegistryError::Import(format!(
                "{} frame duration must be finite and > 0",
                ctx.source_path()
            )));
        }
        frame_durations.push(frame.duration);
    }
    let mut frame_offsets = Vec::with_capacity(frame_durations.len() + 1);
    frame_offsets.push(0.0);
    let mut elapsed = 0.0;
    for duration in &frame_durations {
        elapsed += *duration;
        frame_offsets.push(elapsed);
    }
    playback_cycle_duration(&frame_offsets, file.direction).ok_or_else(|| {
        AssetRegistryError::Import(format!("{} direction period is invalid", ctx.source_path()))
    })?;
    if file.repeat_count != 0
        && playback_repeat_duration(&frame_offsets, file.repeat_count, file.direction).is_none()
    {
        return Err(AssetRegistryError::Import(format!(
            "{} playback duration must be finite",
            ctx.source_path()
        )));
    }

    let stored = StoredAnimationClip2D {
        frames: frame_ids,
        frame_durations,
        repeat_count: file.repeat_count,
        direction: file.direction,
    };

    let bytes = encode_stored(&stored).map_err(|err| {
        AssetRegistryError::Import(format!("failed to serialize AnimationClip2D: {err}"))
    })?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(
        ctx,
        <acacia_animation2d::AnimationClip2D as acacia_core::Asset>::TYPE_NAME,
        &bytes,
        dependencies,
    )
}

#[cfg(feature = "acacia-animation3d")]
fn import_animation_clip_3d(
    ctx: &ImportExecuteRequest,
) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(ctx.source_path())?;
    let file: AnimationClip3DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path()))
    })?;
    if file.type_name != <acacia_animation3d::AnimationClip3D as acacia_core::Asset>::TYPE_NAME {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip3D",
            ctx.source_path()
        )));
    }
    if file.schema != ANIMATION_CLIP_3D_SCHEMA_V1 {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_3D_SCHEMA_V1}",
            ctx.source_path()
        )));
    }
    if !(file.duration.is_finite() && file.duration >= 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} duration must be finite and >= 0",
            ctx.source_path()
        )));
    }
    if !(file.sample_rate.is_finite() && file.sample_rate > 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} sample_rate must be finite and > 0",
            ctx.source_path()
        )));
    }

    let mut clip = acacia_animation3d::AnimationClip3D::new(
        file.skeleton.unwrap_or(AssetId::NIL),
        file.duration,
        file.sample_rate,
    );
    clip.loop_mode = file.loop_mode;
    for (index, track) in file.tracks.into_iter().enumerate() {
        let prefix = format!("tracks[{index}]");
        clip.tracks.push(BoneTrack {
            bone_index: track.bone_index,
            translations: animation_curve_vec3_from_document(
                track.translations,
                &format!("{prefix}.translations"),
                ctx.source_path(),
            )?,
            rotations: animation_curve_quat_from_document(
                track.rotations,
                &format!("{prefix}.rotations"),
                ctx.source_path(),
            )?,
            scales: animation_curve_vec3_from_document(
                track.scales,
                &format!("{prefix}.scales"),
                ctx.source_path(),
            )?,
        });
    }
    for (index, track) in file.morph_tracks.into_iter().enumerate() {
        let prefix = format!("morph_tracks[{index}]");
        if track.target_name.trim().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{} {prefix}.target_name must not be empty",
                ctx.source_path()
            )));
        }
        clip.morph_tracks.push(MorphTrack {
            target_name: track.target_name,
            weights: animation_curve_f32_from_document(
                track.weights,
                &format!("{prefix}.weights"),
                ctx.source_path(),
            )?,
        });
    }
    if let Some(root_motion) = file.root_motion {
        clip.root_motion = Some(RootMotionTrack {
            translations: animation_curve_vec3_from_document(
                root_motion.translations,
                "root_motion.translations",
                ctx.source_path(),
            )?,
            rotations: animation_curve_quat_from_document(
                root_motion.rotations,
                "root_motion.rotations",
                ctx.source_path(),
            )?,
        });
    }
    let bytes = acacia_animation3d::asset_codec::encode(&clip).map_err(|err| {
        AssetRegistryError::Import(format!("failed to encode AnimationClip3D: {err}"))
    })?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(
        ctx,
        <acacia_animation3d::AnimationClip3D as acacia_core::Asset>::TYPE_NAME,
        &bytes,
        dependencies,
    )
}

#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
fn write_single_output(
    ctx: &ImportExecuteRequest,
    type_name: &str,
    bytes: &[u8],
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let output_path = ctx.output_path(ctx.asset_id());
    let output_dir = Path::new(&output_path).parent().ok_or_else(|| {
        AssetRegistryError::Import("acaciadata cache path has no parent".to_string())
    })?;
    fs::create_dir_all(output_dir)?;
    fs::write(&output_path, bytes)?;
    Ok(ImportResult {
        outputs: vec![ImportOutput {
            asset_id: ctx.asset_id(),
            subasset: None,
            type_name: type_name.to_string(),
            output_path,
            dependencies,
        }],
    })
}

#[cfg(test)]
#[path = "tests/acaciadata_importer/mod.rs"]
mod tests;

mod analysis;
