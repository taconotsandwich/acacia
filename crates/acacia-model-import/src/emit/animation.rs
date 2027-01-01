use crate::document::{ModelAnimation, ModelBoneTrack, ModelDocument, ModelMorphTrack};
use acacia_animation_core::LoopMode;
use acacia_animation3d::clip::ResolvedClipCompression;
use acacia_animation3d::{
    AnimationClip3D, BoneTrack, ClipCompressionError, ClipCompressionSettings, MorphTrack, engine,
    scoped_morph_target_name,
};
use acacia_core::AssetId;

pub(super) fn build_clip(animation: &ModelAnimation, skeleton_id: AssetId) -> AnimationClip3D {
    let mut clip = engine::clip_new(skeleton_id, animation.duration, animation.sample_rate);
    *engine::clip_tracks_mut(&mut clip) =
        acacia_animation3d::ClipTrackStorage::Resident(acacia_animation3d::ClipTracks {
            bones: animation.bone_tracks.iter().map(build_bone_track).collect(),
            morphs: animation.morph_tracks.iter().map(build_morph_track).collect(),
        });
    *engine::clip_loop_mode_mut(&mut clip) = if animation.looping {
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
            doc.animations
                .iter()
                .any(|animation| animation.bone_tracks.iter().any(|track| track.bone_index == bone))
        },
        |name| {
            doc.animations.iter().any(|animation| {
                animation
                    .morph_tracks
                    .iter()
                    .any(|track| scoped_morph_target_name(track.target_bone_index, &track.target_name) == name)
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
    clip.compressed(&settings.for_tracks(engine::clip_tracks(&clip).resident()?))
}

fn build_bone_track(track: &ModelBoneTrack) -> BoneTrack {
    BoneTrack {
        bone_index: track.bone_index,
        translations: acacia_curve::engine::curve_from_unchecked_keys(track.translations.clone(), track.interpolation),
        rotations: acacia_curve::engine::curve_from_unchecked_keys(track.rotations.clone(), track.interpolation),
        scales: acacia_curve::engine::curve_from_unchecked_keys(track.scales.clone(), track.interpolation),
    }
}

fn build_morph_track(track: &ModelMorphTrack) -> MorphTrack {
    MorphTrack {
        target_name: scoped_morph_target_name(track.target_bone_index, &track.target_name),
        weights: acacia_curve::engine::curve_from_unchecked_keys(track.weights.clone(), track.interpolation),
    }
}
