//! Typed `.acaciadata` importer.
//!
//! Most data assets are copied as TOML after reading their `type = "..."`
//! header into the registry. Runtime asset types that need baked cache formats
//! are converted here while keeping `.acaciadata` as the public authoring file.

use std::fs;
use std::path::Path;

#[cfg(feature = "acacia-animation")]
use acacia_animation::clip::{LoopMode, RootMotionTrack};
#[cfg(feature = "acacia-animation")]
use acacia_animation::{AnimationCurve, BoneTrack, InterpolationMode, Keyframe, MorphTrack};
use acacia_asset::{
    hash_bytes, hash_file, read_acaciadata_type_header, AssetRegistryError, ImportContext,
    ImportOutput, ImportResult, Importer,
};
use acacia_core::AssetId;
#[cfg(feature = "acacia-render2d")]
use acacia_render2d::sprite_asset::StoredAnimationClip2D;
#[cfg(feature = "acacia-render2d")]
use acacia_render2d::PlaybackDirection;
#[cfg(feature = "acacia-animation")]
use glam::{Quat, Vec3};
use serde::Deserialize;

pub const ACACIADATA_IMPORTER_VERSION: &str = "1";
#[cfg(feature = "acacia-render2d")]
const ANIMATION_CLIP_2D_SCHEMA: &str = "acacia.animation_clip_2d.v1";
#[cfg(feature = "acacia-animation")]
const ANIMATION_CLIP_3D_SCHEMA: &str = "acacia.animation_clip_3d.v1";

#[cfg(feature = "acacia-render2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    frame_duration: f32,
    loop_mode: LoopMode,
    #[serde(default)]
    direction: PlaybackDirection,
    frames: Vec<AnimationClip2DFrame>,
}

#[cfg(feature = "acacia-render2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DFrame {
    sprite: String,
    #[serde(default)]
    duration: Option<f32>,
}

#[cfg(feature = "acacia-animation")]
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
    loop_mode: LoopMode,
    #[serde(default)]
    skeleton: Option<AssetId>,
    #[serde(default)]
    tracks: Vec<AnimationClip3DBoneTrackDocument>,
    #[serde(default)]
    morph_tracks: Vec<AnimationClip3DMorphTrackDocument>,
    #[serde(default)]
    root_motion: Option<AnimationClip3DRootMotionDocument>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DBoneTrackDocument {
    bone_index: u16,
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
    scales: AnimationCurveDocument<[f32; 3]>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DMorphTrackDocument {
    target_name: String,
    weights: AnimationCurveDocument<f32>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DRootMotionDocument {
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationCurveDocument<T> {
    #[serde(default = "default_interpolation_linear")]
    interpolation: InterpolationMode,
    keyframes: Vec<AnimationKeyframeDocument<T>>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationKeyframeDocument<T> {
    time: f32,
    value: T,
}

#[cfg(feature = "acacia-animation")]
fn default_loop_mode_once() -> LoopMode {
    LoopMode::Once
}

#[cfg(feature = "acacia-animation")]
fn default_interpolation_linear() -> InterpolationMode {
    InterpolationMode::Linear
}

#[cfg(feature = "acacia-animation")]
fn ensure_finite(value: f32, field: &str, source_path: &str) -> Result<f32, AssetRegistryError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must be finite"
        )))
    }
}

#[cfg(feature = "acacia-animation")]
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

#[cfg(feature = "acacia-animation")]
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

#[cfg(feature = "acacia-animation")]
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

#[cfg(feature = "acacia-animation")]
fn animation_curve_vec3_from_document(
    curve: AnimationCurveDocument<[f32; 3]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Vec3>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, vec3_from_array)
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_quat_from_document(
    curve: AnimationCurveDocument<[f32; 4]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Quat>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, quat_from_array)
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_f32_from_document(
    curve: AnimationCurveDocument<f32>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<f32>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, |value, field, source_path| {
        ensure_finite(value, field, source_path)
    })
}

pub struct AcaciaDataImporter;

impl Importer for AcaciaDataImporter {
    fn id(&self) -> &'static str {
        "acaciadata"
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }

    fn version(&self) -> &'static str {
        ACACIADATA_IMPORTER_VERSION
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        match read_acaciadata_type_header(source).as_deref() {
            #[cfg(feature = "acacia-render2d")]
            Some("AnimationClip2D") => import_animation_clip_2d(ctx),
            #[cfg(not(feature = "acacia-render2d"))]
            Some("AnimationClip2D") => {
                unsupported_typed_acaciadata(ctx, "AnimationClip2D", "acacia-render2d")
            }
            #[cfg(feature = "acacia-animation")]
            Some("AnimationClip3D") => import_animation_clip_3d(ctx),
            #[cfg(not(feature = "acacia-animation"))]
            Some("AnimationClip3D") => {
                unsupported_typed_acaciadata(ctx, "AnimationClip3D", "acacia-animation")
            }
            Some(type_name) => copy_typed_acaciadata(ctx, type_name.to_string()),
            None => copy_typed_acaciadata(ctx, "TextAsset".to_string()),
        }
    }
}

fn copy_typed_acaciadata(
    ctx: &mut ImportContext,
    type_name: String,
) -> Result<ImportResult, AssetRegistryError> {
    let source = Path::new(&ctx.source_path);
    let output_path_str = ctx.cache_path(ctx.asset_id);
    let output_path = Path::new(&output_path_str).to_path_buf();
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, &output_path)?;
    let output_hash = hash_file(&output_path)?;
    Ok(ImportResult::single(
        ctx.asset_id,
        type_name,
        output_path.to_string_lossy().to_string(),
        output_hash,
        std::mem::take(&mut ctx.dependencies),
    ))
}

#[cfg(any(not(feature = "acacia-render2d"), not(feature = "acacia-animation")))]
fn unsupported_typed_acaciadata(
    ctx: &ImportContext,
    type_name: &str,
    package: &str,
) -> Result<ImportResult, AssetRegistryError> {
    Err(AssetRegistryError::Import(format!(
        "{} requires engine package {package} to import {type_name}",
        ctx.source_path
    )))
}

#[cfg(feature = "acacia-render2d")]
fn import_animation_clip_2d(ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(&ctx.source_path)?;
    let file: AnimationClip2DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path))
    })?;
    if file.type_name != "AnimationClip2D" {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip2D",
            ctx.source_path
        )));
    }
    if file.schema != ANIMATION_CLIP_2D_SCHEMA {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_2D_SCHEMA}",
            ctx.source_path
        )));
    }
    if file.frames.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "{} contains no [[frames]] entries",
            ctx.source_path
        )));
    }
    if !(file.frame_duration.is_finite() && file.frame_duration > 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} frame_duration must be finite and > 0",
            ctx.source_path
        )));
    }

    let mut frame_ids = Vec::with_capacity(file.frames.len());
    let mut frame_durations = Vec::with_capacity(file.frames.len());
    let mut has_custom_durations = false;
    for frame in &file.frames {
        let id = ctx.resolve_asset_reference(&frame.sprite).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{} could not resolve frame reference '{}'",
                ctx.source_path, frame.sprite
            ))
        })?;
        ctx.dependencies.push(id);
        frame_ids.push(id);
        let duration = frame.duration.unwrap_or(file.frame_duration);
        if !(duration.is_finite() && duration > 0.0) {
            return Err(AssetRegistryError::Import(format!(
                "{} frame duration must be finite and > 0",
                ctx.source_path
            )));
        }
        if frame.duration.is_some() {
            has_custom_durations = true;
        }
        frame_durations.push(duration);
    }

    let stored = StoredAnimationClip2D {
        frames: frame_ids,
        frame_duration: file.frame_duration,
        frame_durations: has_custom_durations.then_some(frame_durations),
        loop_mode: file.loop_mode,
        direction: file.direction,
    };

    let toml_str = toml::to_string(&stored).map_err(|err| {
        AssetRegistryError::Import(format!("failed to serialize AnimationClip2D: {err}"))
    })?;
    let dependencies = std::mem::take(&mut ctx.dependencies);
    write_single_output(
        ctx,
        "AnimationClip2D",
        "sprite-anim",
        toml_str.as_bytes(),
        dependencies,
    )
}

#[cfg(feature = "acacia-animation")]
fn import_animation_clip_3d(ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(&ctx.source_path)?;
    let file: AnimationClip3DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path))
    })?;
    if file.type_name != "AnimationClip3D" {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip3D",
            ctx.source_path
        )));
    }
    if file.schema != ANIMATION_CLIP_3D_SCHEMA {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_3D_SCHEMA}",
            ctx.source_path
        )));
    }
    if !(file.duration.is_finite() && file.duration >= 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} duration must be finite and >= 0",
            ctx.source_path
        )));
    }
    if !(file.sample_rate.is_finite() && file.sample_rate > 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} sample_rate must be finite and > 0",
            ctx.source_path
        )));
    }

    let mut clip = acacia_animation::AnimationClip3D::new(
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
                &ctx.source_path,
            )?,
            rotations: animation_curve_quat_from_document(
                track.rotations,
                &format!("{prefix}.rotations"),
                &ctx.source_path,
            )?,
            scales: animation_curve_vec3_from_document(
                track.scales,
                &format!("{prefix}.scales"),
                &ctx.source_path,
            )?,
        });
    }
    for (index, track) in file.morph_tracks.into_iter().enumerate() {
        let prefix = format!("morph_tracks[{index}]");
        if track.target_name.trim().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{} {prefix}.target_name must not be empty",
                ctx.source_path
            )));
        }
        clip.morph_tracks.push(MorphTrack {
            target_name: track.target_name,
            weights: animation_curve_f32_from_document(
                track.weights,
                &format!("{prefix}.weights"),
                &ctx.source_path,
            )?,
        });
    }
    if let Some(root_motion) = file.root_motion {
        clip.root_motion = Some(RootMotionTrack {
            translations: animation_curve_vec3_from_document(
                root_motion.translations,
                "root_motion.translations",
                &ctx.source_path,
            )?,
            rotations: animation_curve_quat_from_document(
                root_motion.rotations,
                "root_motion.rotations",
                &ctx.source_path,
            )?,
        });
    }
    let bytes = bincode::serialize(&clip).map_err(|err| {
        AssetRegistryError::Import(format!("failed to encode AnimationClip3D: {err}"))
    })?;
    let dependencies = std::mem::take(&mut ctx.dependencies);
    write_single_output(ctx, "AnimationClip3D", "animclip", &bytes, dependencies)
}

fn write_single_output(
    ctx: &ImportContext,
    type_name: &str,
    extension: &str,
    bytes: &[u8],
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let cache_bin = ctx.cache_path(ctx.asset_id);
    let cache_bin_path = Path::new(&cache_bin);
    let cache_parent = cache_bin_path.parent().ok_or_else(|| {
        AssetRegistryError::Import("acaciadata cache path has no parent".to_string())
    })?;
    fs::create_dir_all(cache_parent)?;
    let output_path = cache_parent.join(format!("{}.{}", ctx.asset_id, extension));
    fs::write(&output_path, bytes)?;
    let output_hash = hash_bytes(bytes);
    Ok(ImportResult {
        output_path: output_path.to_string_lossy().to_string(),
        output_hash: output_hash.clone(),
        dependencies: dependencies.clone(),
        outputs: vec![ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: type_name.to_string(),
            output_path: output_path.to_string_lossy().to_string(),
            output_hash,
            dependencies,
        }],
    })
}
