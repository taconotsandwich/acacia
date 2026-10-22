//! The 2D and 3D animation clip types of `.acaciadata`, which bake to the
//! narrower stored clip formats of their engine packages.

use std::sync::Arc;

#[cfg(feature = "acacia-animation2d")]
use acacia_animation2d::{
    PlaybackDirection, StoredAnimationClip2D, playback_cycle_duration, playback_repeat_duration,
};
#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::clip::{LoopMode as LoopMode3D, RootMotionTrack};
#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::{AnimationCurve, BoneTrack, InterpolationMode, Keyframe, MorphTrack};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use acacia_core::AssetId;
#[cfg(feature = "acacia-animation2d")]
use acacia_import_support::sprite_emit::encode_stored;
#[cfg(feature = "acacia-animation3d")]
use glam::{Quat, Vec3};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use serde::Deserialize;

#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use super::authored_enum;
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use super::registry::import_analysis;
use super::registry::{TypedDataImporter, UnavailableTypedData};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use super::source::AcaciaDataSource;
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use super::typed::write_single_output;

const ANIMATION_CLIP_2D_TYPE_NAME: &str = "acacia.animation2d.animationclip2d";
const ANIMATION_CLIP_3D_TYPE_NAME: &str = "acacia.animation3d.animationclip3d";
#[cfg(feature = "acacia-animation2d")]
const ANIMATION_CLIP_2D_SCHEMA: &str = "acacia.animation_clip_2d";
#[cfg(feature = "acacia-animation3d")]
const ANIMATION_CLIP_3D_SCHEMA_V1: &str = "acacia.animation_clip_3d.v1";

/// The importer of 2D animation clips, when the project enables their
/// package.
pub(super) fn animation_clip_2d(enabled: bool) -> Arc<dyn TypedDataImporter> {
    #[cfg(feature = "acacia-animation2d")]
    if enabled {
        return Arc::new(AnimationClip2DImporter);
    }
    #[cfg(not(feature = "acacia-animation2d"))]
    let _ = enabled;
    Arc::new(UnavailableTypedData {
        type_name: ANIMATION_CLIP_2D_TYPE_NAME,
        package: "acacia-animation2d",
    })
}

/// The importer of 3D animation clips, when the project enables their
/// package.
pub(super) fn animation_clip_3d(enabled: bool) -> Arc<dyn TypedDataImporter> {
    #[cfg(feature = "acacia-animation3d")]
    if enabled {
        return Arc::new(AnimationClip3DImporter);
    }
    #[cfg(not(feature = "acacia-animation3d"))]
    let _ = enabled;
    Arc::new(UnavailableTypedData {
        type_name: ANIMATION_CLIP_3D_TYPE_NAME,
        package: "acacia-animation3d",
    })
}

#[cfg(feature = "acacia-animation2d")]
struct AnimationClip2DImporter;

#[cfg(feature = "acacia-animation2d")]
impl TypedDataImporter for AnimationClip2DImporter {
    fn type_name(&self) -> &'static str {
        ANIMATION_CLIP_2D_TYPE_NAME
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let document: AnimationClip2DDocument = source.deserialize()?;
        Ok(import_analysis(&self.action())?.with_resolved_asset_references(
            request,
            document.frames.into_iter().map(|frame| frame.sprite),
        )?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_animation_clip_2d(request, source)
    }
}

#[cfg(feature = "acacia-animation3d")]
struct AnimationClip3DImporter;

#[cfg(feature = "acacia-animation3d")]
impl TypedDataImporter for AnimationClip3DImporter {
    fn type_name(&self) -> &'static str {
        ANIMATION_CLIP_3D_TYPE_NAME
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let document: AnimationClip3DDocument = source.deserialize()?;
        let analysis = import_analysis(&self.action())?;
        match document.skeleton.filter(|id| *id != AssetId::NIL) {
            Some(skeleton) => {
                Ok(analysis.with_resolved_asset_references(request, [skeleton.to_string()])?)
            }
            None => Ok(analysis),
        }
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_animation_clip_3d(request, source)
    }
}

#[cfg(feature = "acacia-animation2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AnimationClip2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    repeat_count: u32,
    #[serde(deserialize_with = "authored_enum::playback_direction")]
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
    #[serde(
        default = "default_loop_mode_once",
        deserialize_with = "authored_enum::loop_mode"
    )]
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
    #[serde(
        default = "default_interpolation_linear",
        deserialize_with = "authored_enum::interpolation_mode"
    )]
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
pub(super) fn quat_from_array(
    value: [f32; 4],
    field: &str,
    source_path: &str,
) -> Result<Quat, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"), source_path)?;
    }
    let quat = Quat::from_xyzw(value[0], value[1], value[2], value[3]);
    let length_squared = quat.length_squared();
    if !length_squared.is_finite() || length_squared <= f32::EPSILON {
        return Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must be a non-zero quaternion with a finite length"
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

#[cfg(feature = "acacia-animation2d")]
fn import_animation_clip_2d(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let file: AnimationClip2DDocument = source.deserialize()?;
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
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let file: AnimationClip3DDocument = source.deserialize()?;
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
