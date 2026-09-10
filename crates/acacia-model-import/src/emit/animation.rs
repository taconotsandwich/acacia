use crate::document::{
    ModelAnimation, ModelBoneTrack, ModelInterpolation, ModelKeyframe, ModelMorphTrack,
};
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

pub(super) fn validate_compression_targets(
    animations: &[ModelAnimation],
    settings: &ClipCompressionSettings,
) -> Result<(), ClipCompressionError> {
    settings.validate()?;
    for bone in settings.bone_tracks.keys() {
        if !animations.iter().any(|animation| {
            animation
                .bone_tracks
                .iter()
                .any(|track| track.bone_index == *bone)
        }) {
            return Err(ClipCompressionError::UnknownTrack(format!("bone {bone}")));
        }
    }
    for name in settings.morph_tracks.keys() {
        if !animations.iter().any(|animation| {
            animation.morph_tracks.iter().any(|track| {
                scoped_morph_target_name(track.target_bone_index, &track.target_name) == *name
            })
        }) {
            return Err(ClipCompressionError::UnknownTrack(format!(
                "morph {name:?}"
            )));
        }
    }
    Ok(())
}

/// Model policy is validated against the union of its clips before selecting
/// the subset for this clip. Sparse clips need not animate every mapped track.
pub(super) fn compress_clip(
    clip: AnimationClip3D,
    settings: &ClipCompressionSettings,
) -> Result<AnimationClip3D, ClipCompressionError> {
    let mut selected = settings.clone();
    let tracks = clip.tracks.resident()?;
    selected
        .bone_tracks
        .retain(|bone, _| tracks.bones.iter().any(|track| track.bone_index == *bone));
    selected
        .morph_tracks
        .retain(|name, _| tracks.morphs.iter().any(|track| track.target_name == *name));
    clip.compressed(&selected)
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
