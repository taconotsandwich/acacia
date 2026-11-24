//! The sprite and 3D animation clip types of `.acaciadata`, which bake to the
//! narrower stored clip formats of their engine packages.

use std::sync::Arc;

#[cfg(feature = "acacia-animation2d")]
use acacia_animation2d::{
    PlaybackDirection, StoredSpriteAnimationClip, playback_cycle_duration, playback_repeat_duration,
};
#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::clip::{LoopMode as LoopMode3D, RootMotionTrack};
#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::{AnimationCurve, BoneTrack, InterpolationMode, Keyframe, MorphTrack};
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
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
use acacia_import_core::source::AcaciaDataSource;
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use acacia_import_core::typed::write_single_output;
#[cfg(feature = "acacia-animation2d")]
use acacia_import_core::typed_data::resolved_reference;
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use acacia_import_core::typed_data::{FieldReference, field_error};
use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};

const SPRITE_ANIMATION_CLIP_TYPE_NAME: &str = "acacia.animation2d.spriteanimationclip";
const ANIMATION_CLIP_3D_TYPE_NAME: &str = "acacia.animation3d.animationclip3d";
#[cfg(feature = "acacia-animation2d")]
const SPRITE_ANIMATION_CLIP_SCHEMA: &str = "acacia.sprite_animation_clip";
#[cfg(feature = "acacia-animation3d")]
const ANIMATION_CLIP_3D_SCHEMA_V1: &str = "acacia.animation_clip_3d.v1";

/// The importer of sprite animation clips, when the project enables their
/// package.
pub(super) fn sprite_animation_clip(enabled: bool) -> Arc<dyn TypedDataImporter> {
    #[cfg(feature = "acacia-animation2d")]
    if enabled {
        return Arc::new(SpriteAnimationClipImporter);
    }
    #[cfg(not(feature = "acacia-animation2d"))]
    let _ = enabled;
    Arc::new(UnavailableTypedData {
        type_name: SPRITE_ANIMATION_CLIP_TYPE_NAME,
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
struct SpriteAnimationClipImporter;

#[cfg(feature = "acacia-animation2d")]
impl TypedDataImporter for SpriteAnimationClipImporter {
    fn type_name(&self) -> &'static str {
        SPRITE_ANIMATION_CLIP_TYPE_NAME
    }

    fn references(
        &self,
        source: AcaciaDataSource<'_>,
    ) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let document: SpriteAnimationClipDocument = source.deserialize()?;
        Ok(document
            .frames
            .into_iter()
            .enumerate()
            .map(|(index, frame)| {
                FieldReference::new(format!("frames[{index}].sprite"), frame.sprite)
            })
            .collect())
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_sprite_animation_clip(request, source)
    }
}

#[cfg(feature = "acacia-animation3d")]
struct AnimationClip3DImporter;

#[cfg(feature = "acacia-animation3d")]
impl TypedDataImporter for AnimationClip3DImporter {
    fn type_name(&self) -> &'static str {
        ANIMATION_CLIP_3D_TYPE_NAME
    }

    fn references(
        &self,
        source: AcaciaDataSource<'_>,
    ) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let document: AnimationClip3DDocument = source.deserialize()?;
        Ok(document
            .skeleton
            .filter(|id| *id != AssetId::NIL)
            .map(|skeleton| FieldReference::new("skeleton", skeleton.to_string()))
            .into_iter()
            .collect())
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
pub(super) struct SpriteAnimationClipDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    repeat_count: u32,
    #[serde(deserialize_with = "authored_enum::playback_direction")]
    direction: PlaybackDirection,
    frames: Vec<SpriteAnimationClipFrame>,
}

#[cfg(feature = "acacia-animation2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpriteAnimationClipFrame {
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
    #[serde(default)]
    tags: Vec<AnimationClip3DTagDocument>,
    #[serde(default)]
    sync_markers: Vec<AnimationClip3DSyncMarkerDocument>,
    #[serde(default)]
    compression: acacia_animation3d::ClipCompressionSettings,
    #[serde(default)]
    streaming: acacia_animation3d::clip::streaming::ClipStreamingSettings,
    /// Which clip this document was copied from, for the editor. It is no
    /// dependency: the copy owns its keys, and imports the same whatever became
    /// of the source.
    #[serde(default, rename = "source")]
    _source: Option<AnimationClip3DSourceDocument>,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DSourceDocument {
    #[serde(rename = "asset")]
    _asset: String,
    #[serde(rename = "output_sha256")]
    _output_sha256: String,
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
struct AnimationClip3DTagDocument {
    name: String,
    start_time: f32,
    end_time: f32,
    #[serde(default)]
    payload: Option<acacia_animation3d::TagPayload>,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DSyncMarkerDocument {
    name: String,
    time: f32,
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
fn ensure_finite(value: f32, field: &str) -> Result<f32, AssetRegistryError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(field_error(field, "must be finite"))
    }
}

#[cfg(feature = "acacia-animation3d")]
fn vec3_from_array(value: [f32; 3], field: &str) -> Result<Vec3, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"))?;
    }
    Ok(Vec3::new(value[0], value[1], value[2]))
}

#[cfg(feature = "acacia-animation3d")]
pub(super) fn quat_from_array(value: [f32; 4], field: &str) -> Result<Quat, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"))?;
    }
    let quat = Quat::from_xyzw(value[0], value[1], value[2], value[3]);
    let length_squared = quat.length_squared();
    if !length_squared.is_finite() || length_squared <= f32::EPSILON {
        return Err(field_error(
            field,
            "must be a non-zero quaternion with a finite length",
        ));
    }
    Ok(quat.normalize())
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_from_document<T, U>(
    curve: AnimationCurveDocument<T>,
    field: &str,
    mut convert: impl FnMut(T, &str) -> Result<U, AssetRegistryError>,
) -> Result<AnimationCurve<U>, AssetRegistryError>
where
    U: serde::Serialize,
{
    if curve.keyframes.is_empty() {
        return Err(field_error(
            format!("{field}.keyframes"),
            "must contain at least one key",
        ));
    }

    let mut keyframes = Vec::with_capacity(curve.keyframes.len());
    for (index, keyframe) in curve.keyframes.into_iter().enumerate() {
        let key_field = format!("{field}.keyframes[{index}]");
        keyframes.push(Keyframe {
            time: ensure_finite(keyframe.time, &format!("{key_field}.time"))?,
            value: convert(keyframe.value, &format!("{key_field}.value"))?,
        });
    }
    Ok(AnimationCurve::new(keyframes, curve.interpolation))
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_vec3_from_document(
    curve: AnimationCurveDocument<[f32; 3]>,
    field: &str,
) -> Result<AnimationCurve<Vec3>, AssetRegistryError> {
    animation_curve_from_document(curve, field, vec3_from_array)
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_quat_from_document(
    curve: AnimationCurveDocument<[f32; 4]>,
    field: &str,
) -> Result<AnimationCurve<Quat>, AssetRegistryError> {
    animation_curve_from_document(curve, field, quat_from_array)
}

#[cfg(feature = "acacia-animation3d")]
fn animation_curve_f32_from_document(
    curve: AnimationCurveDocument<f32>,
    field: &str,
) -> Result<AnimationCurve<f32>, AssetRegistryError> {
    animation_curve_from_document(curve, field, ensure_finite)
}

#[cfg(feature = "acacia-animation2d")]
fn import_sprite_animation_clip(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let file: SpriteAnimationClipDocument = source.deserialize()?;
    if file.type_name != <acacia_animation2d::SpriteAnimationClip as acacia_core::Asset>::TYPE_NAME
    {
        return Err(field_error("type", "must be SpriteAnimationClip"));
    }
    if file.schema != SPRITE_ANIMATION_CLIP_SCHEMA {
        return Err(field_error(
            "schema",
            format!("must be {SPRITE_ANIMATION_CLIP_SCHEMA}"),
        ));
    }
    if file.frames.is_empty() {
        return Err(field_error("frames", "must contain at least one frame"));
    }
    let mut frame_ids = Vec::with_capacity(file.frames.len());
    let mut frame_durations = Vec::with_capacity(file.frames.len());
    for (index, frame) in file.frames.iter().enumerate() {
        frame_ids.push(resolved_reference(
            ctx,
            &format!("frames[{index}].sprite"),
            &frame.sprite,
        )?);
        if !(frame.duration.is_finite() && frame.duration > 0.0) {
            return Err(field_error(
                format!("frames[{index}].duration"),
                "must be finite and > 0",
            ));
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
    playback_cycle_duration(&frame_offsets, file.direction)
        .ok_or_else(|| field_error("direction", "has no valid playback period"))?;
    if file.repeat_count != 0
        && playback_repeat_duration(&frame_offsets, file.repeat_count, file.direction).is_none()
    {
        return Err(field_error(
            "repeat_count",
            "makes the playback duration infinite",
        ));
    }

    let stored = StoredSpriteAnimationClip {
        frames: frame_ids,
        frame_durations,
        repeat_count: file.repeat_count,
        direction: file.direction,
    };

    let bytes = encode_stored(&stored).map_err(|err| {
        AssetRegistryError::Import(format!("failed to serialize SpriteAnimationClip: {err}"))
    })?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(
        ctx,
        <acacia_animation2d::SpriteAnimationClip as acacia_core::Asset>::TYPE_NAME,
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
        return Err(field_error("type", "must be AnimationClip3D"));
    }
    if file.schema != ANIMATION_CLIP_3D_SCHEMA_V1 {
        return Err(field_error(
            "schema",
            format!("must be {ANIMATION_CLIP_3D_SCHEMA_V1}"),
        ));
    }
    if !(file.duration.is_finite() && file.duration >= 0.0) {
        return Err(field_error("duration", "must be finite and >= 0"));
    }
    if !(file.sample_rate.is_finite() && file.sample_rate > 0.0) {
        return Err(field_error("sample_rate", "must be finite and > 0"));
    }

    let mut clip = acacia_animation3d::AnimationClip3D::new(
        file.skeleton.unwrap_or(AssetId::NIL),
        file.duration,
        file.sample_rate,
    );
    clip.loop_mode = file.loop_mode;
    for (index, track) in file.tracks.into_iter().enumerate() {
        let prefix = format!("tracks[{index}]");
        clip.tracks
            .resident_mut()
            .expect("new authored clip is resident")
            .bones
            .push(BoneTrack {
                bone_index: track.bone_index,
                translations: animation_curve_vec3_from_document(
                    track.translations,
                    &format!("{prefix}.translations"),
                )?,
                rotations: animation_curve_quat_from_document(
                    track.rotations,
                    &format!("{prefix}.rotations"),
                )?,
                scales: animation_curve_vec3_from_document(
                    track.scales,
                    &format!("{prefix}.scales"),
                )?,
            });
    }
    for (index, track) in file.morph_tracks.into_iter().enumerate() {
        let prefix = format!("morph_tracks[{index}]");
        if track.target_name.trim().is_empty() {
            return Err(field_error(
                format!("{prefix}.target_name"),
                "must not be empty",
            ));
        }
        clip.tracks
            .resident_mut()
            .expect("new authored clip is resident")
            .morphs
            .push(MorphTrack {
                target_name: track.target_name,
                weights: animation_curve_f32_from_document(
                    track.weights,
                    &format!("{prefix}.weights"),
                )?,
            });
    }
    if let Some(root_motion) = file.root_motion {
        clip.root_motion = Some(RootMotionTrack {
            translations: animation_curve_vec3_from_document(
                root_motion.translations,
                "root_motion.translations",
            )?,
            rotations: animation_curve_quat_from_document(
                root_motion.rotations,
                "root_motion.rotations",
            )?,
        });
    }
    for (index, tag) in file.tags.into_iter().enumerate() {
        let prefix = format!("tags[{index}]");
        if tag.name.trim().is_empty() {
            return Err(field_error(format!("{prefix}.name"), "must not be empty"));
        }
        let start_time = ensure_finite(tag.start_time, &format!("{prefix}.start_time"))?;
        let end_time = ensure_finite(tag.end_time, &format!("{prefix}.end_time"))?;
        if end_time < start_time {
            return Err(field_error(
                format!("{prefix}.end_time"),
                "must not precede start_time",
            ));
        }
        clip.tags.push(acacia_animation3d::AnimationTag {
            name: tag.name,
            start_time,
            end_time,
            payload: tag.payload.unwrap_or(acacia_animation3d::TagPayload::None),
        });
    }
    for (index, marker) in file.sync_markers.into_iter().enumerate() {
        let prefix = format!("sync_markers[{index}]");
        if marker.name.trim().is_empty() {
            return Err(field_error(format!("{prefix}.name"), "must not be empty"));
        }
        clip.sync_markers
            .push(acacia_animation3d::sync::SyncMarker {
                name: marker.name,
                time: ensure_finite(marker.time, &format!("{prefix}.time"))?,
            });
    }
    let compression = resolve_compression(ctx, file.skeleton, &file.compression)?;
    let clip = clip
        .compressed(&compression)
        .map_err(|error| field_error("compression", error.to_string()))?;
    file.streaming
        .validate()
        .map_err(|error| field_error("streaming", error.to_string()))?;
    let (clip, segments) = if file.streaming.enabled {
        let baked = clip
            .segmented(ctx.asset_id(), "", file.streaming.segment_seconds)
            .map_err(|error| field_error("streaming", error.to_string()))?;
        (baked.clip, baked.segments)
    } else {
        (clip, Vec::new())
    };
    let bytes = acacia_animation3d::asset_codec::encode(&clip).map_err(|err| {
        AssetRegistryError::Import(format!("failed to encode AnimationClip3D: {err}"))
    })?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    let mut result = write_single_output(
        ctx,
        <acacia_animation3d::AnimationClip3D as acacia_core::Asset>::TYPE_NAME,
        &bytes,
        dependencies,
    )?;
    for segment in segments {
        let output_path = ctx.output_path(segment.id);
        std::fs::write(&output_path, &segment.bytes)?;
        result.outputs.push(acacia_asset::ImportOutput {
            asset_id: segment.id,
            subasset: Some(segment.fragment),
            type_name:
                <acacia_animation3d::clip::streaming::ClipSegment as acacia_core::Asset>::TYPE_NAME
                    .into(),
            output_path,
            dependencies: Vec::new(),
        });
    }
    Ok(result)
}

/// Bind compression overrides to the clip skeleton's bone names. The skeleton
/// is read only when an override names a bone.
#[cfg(feature = "acacia-animation3d")]
fn resolve_compression(
    ctx: &ImportExecuteRequest,
    skeleton: Option<AssetId>,
    settings: &acacia_animation3d::ClipCompressionSettings,
) -> Result<acacia_animation3d::clip::ResolvedClipCompression, AssetRegistryError> {
    let bone_names = if !settings.names_bones() {
        Vec::new()
    } else if let Some(skeleton) = skeleton.filter(|id| *id != AssetId::NIL) {
        let bytes = ctx.read_asset_dependency(skeleton)?;
        let decoded: acacia_animation3d::Skeleton = acacia_animation3d::asset_codec::decode(&bytes)
            .map_err(|error| {
                AssetRegistryError::Import(format!(
                    "{} skeleton {skeleton}: {error}",
                    ctx.source_path()
                ))
            })?;
        decoded.bone_names
    } else {
        return Err(field_error(
            "compression",
            "overrides name skeleton bones; set `skeleton` so they can be resolved",
        ));
    };
    settings
        .resolve(&bone_names)
        .map_err(|error| field_error("compression", error.to_string()))
}
