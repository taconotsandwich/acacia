use crate::document::{
    ModelAnimation, ModelBoneTrack, ModelDocument, ModelInterpolation, ModelKeyframe,
    ModelMorphTrack,
};
use acacia_animation3d::clip::ResolvedClipCompression;
use acacia_animation3d::{
    AnimationClip3D, AnimationCurve, BoneTrack, ClipCompressionError, ClipCompressionSettings,
    InterpolationMode, Keyframe, LoopMode, MorphTrack, scoped_morph_target_name,
};
use acacia_core::AssetId;

pub(super) fn build_clip(animation: &ModelAnimation, skeleton_id: AssetId) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton_id, animation.duration, animation.sample_rate);
    clip.tracks = acacia_animation3d::ClipTrackStorage::Resident(acacia_animation3d::ClipTracks {
        bones: animation.bone_tracks.iter().map(build_bone_track).collect(),
        morphs: animation
            .morph_tracks
            .iter()
            .map(build_morph_track)
            .collect(),
    });
    clip.loop_mode = if animation.looping {
        LoopMode::Loop
    } else {
        LoopMode::Once
    };
    clip
}

/// Bind the model's compression policy to its skeleton's bone names. Every
/// clip shares the policy, so an override must name a track some clip animates.
pub(super) fn resolve_compression(
    doc: &ModelDocument,
    settings: &ClipCompressionSettings,
) -> Result<ResolvedClipCompression, ClipCompressionError> {
    let bone_names = doc
        .skeleton
        .as_ref()
        .map_or(&[][..], |skeleton| skeleton.bone_names.as_slice());
    let resolved = settings.resolve(bone_names)?;
    resolved.require_tracks(
        |bone| {
            doc.animations.iter().any(|animation| {
                animation
                    .bone_tracks
                    .iter()
                    .any(|track| track.bone_index == bone)
            })
        },
        |name| {
            doc.animations.iter().any(|animation| {
                animation.morph_tracks.iter().any(|track| {
                    scoped_morph_target_name(track.target_bone_index, &track.target_name) == name
                })
            })
        },
    )?;
    Ok(resolved)
}

/// Sparse clips need not animate every overridden track; each clip applies
/// the overrides for the tracks it has.
pub(super) fn compress_clip(
    clip: AnimationClip3D,
    settings: &ResolvedClipCompression,
) -> Result<AnimationClip3D, ClipCompressionError> {
    clip.compressed(&settings.for_tracks(clip.tracks.resident()?))
}

fn build_bone_track(track: &ModelBoneTrack) -> BoneTrack {
    let interpolation = interpolation_mode(track.interpolation);
    BoneTrack {
        bone_index: track.bone_index,
        translations: AnimationCurve::new(keyframes(&track.translations), interpolation),
        rotations: AnimationCurve::new(keyframes(&track.rotations), interpolation),
        scales: AnimationCurve::new(keyframes(&track.scales), interpolation),
    }
}

fn build_morph_track(track: &ModelMorphTrack) -> MorphTrack {
    MorphTrack {
        target_name: scoped_morph_target_name(track.target_bone_index, &track.target_name),
        weights: AnimationCurve::new(
            keyframes(&track.weights),
            interpolation_mode(track.interpolation),
        ),
    }
}

fn keyframes<T: Copy + serde::Serialize>(source: &[ModelKeyframe<T>]) -> Vec<Keyframe<T>> {
    source
        .iter()
        .map(|keyframe| Keyframe {
            time: keyframe.time,
            value: keyframe.value,
        })
        .collect()
}

fn interpolation_mode(mode: ModelInterpolation) -> InterpolationMode {
    match mode {
        ModelInterpolation::Step => InterpolationMode::Step,
        ModelInterpolation::Linear => InterpolationMode::Linear,
        ModelInterpolation::CubicSpline => InterpolationMode::CubicSpline,
    }
}
