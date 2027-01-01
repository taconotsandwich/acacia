//! The 3D animation clip type of `.acaciadata`, baked to the stored clip
//! format of its engine package.

use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use std::sync::Arc;

use acacia_animation_core::{LoopMode as LoopMode3D, SyncMarker, TagPayload};
use acacia_animation3d::clip::RootMotionTrack;
use acacia_animation3d::{BoneTrack, MorphTrack};
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::{AssetId, Quaternion, Vector3};
use serde::Deserialize;

use acacia_import_core::authored_enum::{Variant, deserialize};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::TypedDataImporter;
use acacia_import_core::typed_data::{FieldReference, field_error};

const ANIMATION_CLIP_3D_TYPE_NAME: &str = "acacia.animation3d.animationclip3d";
use acacia_animation3d::clip::ANIMATION_CLIP_SCHEMA;

pub(crate) fn animation_clip_3d() -> Arc<dyn TypedDataImporter> {
    Arc::new(AnimationClip3DImporter)
}

struct AnimationClip3DImporter;

impl TypedDataImporter for AnimationClip3DImporter {
    fn type_name(&self) -> &'static str {
        ANIMATION_CLIP_3D_TYPE_NAME
    }

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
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
    #[serde(default = "default_loop_mode_once", deserialize_with = "loop_mode")]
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DSourceDocument {
    #[serde(rename = "asset")]
    _asset: String,
    #[serde(rename = "output_sha256")]
    _output_sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DBoneTrackDocument {
    bone_index: u16,
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
    scales: AnimationCurveDocument<[f32; 3]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DMorphTrackDocument {
    target_name: String,
    weights: AnimationCurveDocument<f32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DRootMotionDocument {
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DTagDocument {
    name: String,
    start_time: f32,
    end_time: f32,
    #[serde(default)]
    payload: Option<TagPayload>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DSyncMarkerDocument {
    name: String,
    time: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationCurveDocument<T> {
    #[serde(default = "default_interpolation_linear", deserialize_with = "interpolation_mode")]
    interpolation: CurveInterpolation,
    keyframes: Vec<AnimationKeyframeDocument<T>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationKeyframeDocument<T> {
    time: f32,
    value: T,
}

fn default_loop_mode_once() -> LoopMode3D {
    LoopMode3D::Once
}

fn default_interpolation_linear() -> CurveInterpolation {
    CurveInterpolation::Linear
}

fn loop_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<LoopMode3D, D::Error> {
    use LoopMode3D::{Loop, Once, PingPong};
    let variants: &[Variant<LoopMode3D>] = &[
        ("Once", Once as i64, Once),
        ("Loop", Loop as i64, Loop),
        ("PingPong", PingPong as i64, PingPong),
    ];
    deserialize(deserializer, "LoopMode", variants)
}

fn interpolation_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<CurveInterpolation, D::Error> {
    use CurveInterpolation::{CubicSpline, Linear, Step};
    let variants: &[Variant<CurveInterpolation>] = &[
        ("Step", Step as i64, Step),
        ("Linear", Linear as i64, Linear),
        ("CubicSpline", CubicSpline as i64, CubicSpline),
    ];
    deserialize(deserializer, "CurveInterpolation", variants)
}

fn ensure_finite(value: f32, field: &str) -> Result<f32, AssetRegistryError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(field_error(field, "must be finite"))
    }
}

fn vec3_from_array(value: [f32; 3], field: &str) -> Result<Vector3, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"))?;
    }
    Ok(Vector3::new(value[0], value[1], value[2]))
}

fn quat_from_array(value: [f32; 4], field: &str) -> Result<Quaternion, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"))?;
    }
    let quat = Quaternion::new(value[0], value[1], value[2], value[3]);
    let length_squared = quat.length_squared();
    if !length_squared.is_finite() || length_squared <= f32::EPSILON {
        return Err(field_error(field, "must be a non-zero quaternion with a finite length"));
    }
    Ok(quat.normalize())
}

fn animation_curve_from_document<T, U>(
    curve: AnimationCurveDocument<T>,
    field: &str,
    mut convert: impl FnMut(T, &str) -> Result<U, AssetRegistryError>,
) -> Result<Curve<U>, AssetRegistryError>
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
        keyframes.push(CurveKey::new(
            ensure_finite(keyframe.time, &format!("{key_field}.time"))?,
            convert(keyframe.value, &format!("{key_field}.value"))?,
        ));
    }
    Ok(acacia_curve::engine::curve_from_unchecked_keys(
        keyframes,
        curve.interpolation,
    ))
}

fn animation_curve_vec3_from_document(
    curve: AnimationCurveDocument<[f32; 3]>,
    field: &str,
) -> Result<Curve<Vector3>, AssetRegistryError> {
    animation_curve_from_document(curve, field, vec3_from_array)
}

fn animation_curve_quat_from_document(
    curve: AnimationCurveDocument<[f32; 4]>,
    field: &str,
) -> Result<Curve<Quaternion>, AssetRegistryError> {
    animation_curve_from_document(curve, field, quat_from_array)
}

fn animation_curve_f32_from_document(
    curve: AnimationCurveDocument<f32>,
    field: &str,
) -> Result<Curve<f32>, AssetRegistryError> {
    animation_curve_from_document(curve, field, ensure_finite)
}

fn import_animation_clip_3d(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let file: AnimationClip3DDocument = source.deserialize()?;
    if file.type_name != <acacia_animation3d::AnimationClip3D as acacia_core::Asset>::TYPE_NAME {
        return Err(field_error("type", "must be AnimationClip3D"));
    }
    if file.schema != ANIMATION_CLIP_SCHEMA {
        return Err(field_error("schema", format!("must be {ANIMATION_CLIP_SCHEMA}")));
    }
    if !(file.duration.is_finite() && file.duration >= 0.0) {
        return Err(field_error("duration", "must be finite and >= 0"));
    }
    if !(file.sample_rate.is_finite() && file.sample_rate > 0.0) {
        return Err(field_error("sample_rate", "must be finite and > 0"));
    }

    let mut clip =
        acacia_animation3d::engine::clip_new(file.skeleton.unwrap_or(AssetId::NIL), file.duration, file.sample_rate);
    *acacia_animation3d::engine::clip_loop_mode_mut(&mut clip) = file.loop_mode;
    for (index, track) in file.tracks.into_iter().enumerate() {
        let prefix = format!("tracks[{index}]");
        acacia_animation3d::engine::clip_tracks_mut(&mut clip)
            .resident_mut()
            .expect("new authored clip is resident")
            .bones
            .push(BoneTrack {
                bone_index: track.bone_index,
                translations: animation_curve_vec3_from_document(
                    track.translations,
                    &format!("{prefix}.translations"),
                )?,
                rotations: animation_curve_quat_from_document(track.rotations, &format!("{prefix}.rotations"))?,
                scales: animation_curve_vec3_from_document(track.scales, &format!("{prefix}.scales"))?,
            });
    }
    for (index, track) in file.morph_tracks.into_iter().enumerate() {
        let prefix = format!("morph_tracks[{index}]");
        if track.target_name.trim().is_empty() {
            return Err(field_error(format!("{prefix}.target_name"), "must not be empty"));
        }
        acacia_animation3d::engine::clip_tracks_mut(&mut clip)
            .resident_mut()
            .expect("new authored clip is resident")
            .morphs
            .push(MorphTrack {
                target_name: track.target_name,
                weights: animation_curve_f32_from_document(track.weights, &format!("{prefix}.weights"))?,
            });
    }
    if let Some(root_motion) = file.root_motion {
        *acacia_animation3d::engine::clip_root_motion_mut(&mut clip) = Some(RootMotionTrack {
            translations: animation_curve_vec3_from_document(root_motion.translations, "root_motion.translations")?,
            rotations: animation_curve_quat_from_document(root_motion.rotations, "root_motion.rotations")?,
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
            return Err(field_error(format!("{prefix}.end_time"), "must not precede start_time"));
        }
        let payload = tag.payload.unwrap_or(TagPayload::None);
        validate_tag_payload(&payload, &prefix)?;
        acacia_animation3d::engine::clip_tags_mut(&mut clip).push(acacia_animation_core::engine::animation_tag_new(
            tag.name, start_time, end_time, payload,
        ));
    }
    for (index, marker) in file.sync_markers.into_iter().enumerate() {
        let prefix = format!("sync_markers[{index}]");
        if marker.name.trim().is_empty() {
            return Err(field_error(format!("{prefix}.name"), "must not be empty"));
        }
        acacia_animation3d::engine::clip_sync_markers_mut(&mut clip).push(SyncMarker {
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
    let bytes = acacia_animation3d::asset_codec::encode(&clip)
        .map_err(|err| AssetRegistryError::Import(format!("failed to encode AnimationClip3D: {err}")))?;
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
        result.outputs.push(acacia_import_core::typed::write_output(
            ctx,
            segment.id,
            Some(segment.fragment),
            <acacia_animation3d::clip::streaming::ClipSegment as acacia_core::Asset>::TYPE_NAME,
            &segment.bytes,
            Vec::new(),
        )?);
    }
    Ok(result)
}

/// Bind compression overrides to the clip skeleton's bone names. The skeleton
/// is read only when an override names a bone.
fn resolve_compression(
    ctx: &ImportExecuteRequest,
    skeleton: Option<AssetId>,
    settings: &acacia_animation3d::ClipCompressionSettings,
) -> Result<acacia_animation3d::clip::ResolvedClipCompression, AssetRegistryError> {
    let bone_names = if !settings.names_bones() {
        Vec::new()
    } else if let Some(skeleton) = skeleton.filter(|id| *id != AssetId::NIL) {
        let bytes = ctx.read_asset_dependency(skeleton)?;
        let decoded: acacia_animation3d::Skeleton3D =
            acacia_animation3d::asset_codec::decode(&bytes).map_err(|error| {
                AssetRegistryError::Import(format!("{} skeleton {skeleton}: {error}", ctx.source_path()))
            })?;
        acacia_animation3d::engine::skeleton_bone_names(&decoded).to_vec()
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

fn validate_tag_payload(payload: &TagPayload, prefix: &str) -> Result<(), AssetRegistryError> {
    if let TagPayload::Map(values) = payload {
        for (key, value) in values {
            let valid = match value {
                acacia_value::Value::Bool(_) | acacia_value::Value::String(_) | acacia_value::Value::Asset(_) => true,
                acacia_value::Value::Int(n) => i32::try_from(*n).is_ok(),
                acacia_value::Value::Float(v) => (*v as f32).is_finite(),
                acacia_value::Value::Vec3(v) => v.is_finite(),
                _ => false,
            };
            if !valid {
                return Err(field_error(
                    format!("{prefix}.payload.{key}"),
                    format!(
                        "unsupported or non-finite tag payload value `{}`",
                        value.shape().as_str()
                    ),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/animation_clip/mod.rs"]
mod tests;
