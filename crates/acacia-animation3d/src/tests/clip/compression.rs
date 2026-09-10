use std::sync::Arc;

use super::*;
use crate::curve::CurveValue;
use crate::{ClipCompressionSettings, ClipSamplingScratch, LoadedClipSource, MorphTrack};

fn source_clip() -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(AssetId::new(), 127.0 / 30.0, 30.0);
    let translations = AnimationCurve::new(
        (0..128)
            .map(|i| {
                let t = i as f32 / 30.0;
                kf(t, Vec3::new(t * 0.3, t.sin(), 0.0))
            })
            .collect(),
        InterpolationMode::Linear,
    );
    let rotations = AnimationCurve::new(
        (0..128)
            .map(|i| {
                let t = i as f32 / 30.0;
                kf(t, Quat::from_rotation_y(t * 0.1))
            })
            .collect(),
        InterpolationMode::Linear,
    );
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: translations.clone(),
        rotations: rotations.clone(),
        scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
    });
    clip.tracks.resident_mut().unwrap().morphs.push(MorphTrack {
        target_name: "smile".into(),
        weights: AnimationCurve::new(
            (0..128)
                .map(|i| kf(i as f32 / 30.0, (i as f32 * 0.02).sin()))
                .collect(),
            InterpolationMode::CubicSpline,
        ),
    });
    clip.root_motion = Some(RootMotionTrack {
        translations,
        rotations,
    });
    clip
}

#[test]
fn ordinary_clip_loader_and_retarget_sampling_context_consume_compressed_keys() {
    let source = source_clip();
    let settings = ClipCompressionSettings::default();
    let packed = source.compressed(&settings).unwrap();
    assert!(
        packed.tracks.resident().unwrap().bones[0]
            .translations
            .is_compressed()
    );
    assert!(
        packed.tracks.resident().unwrap().bones[0]
            .rotations
            .is_compressed()
    );
    assert!(
        packed.tracks.resident().unwrap().morphs[0]
            .weights
            .is_compressed()
    );
    assert!(packed.tracks.resident().unwrap().bones[0].scales.is_empty());
    assert!(
        !source.tracks.resident().unwrap().bones[0]
            .translations
            .is_compressed()
    );
    let raw_bytes = crate::asset_codec::encode(&source).unwrap();
    let bytes = crate::asset_codec::encode(&packed).unwrap();
    assert!(bytes.len() < raw_bytes.len());
    let mut context = LoadContext::new(AssetId::new());
    let loaded = AnimationClipLoader3D.load(&bytes, &mut context).unwrap();
    assert!(
        loaded.tracks.resident().unwrap().bones[0]
            .translations
            .is_compressed()
    );
    let mut skeleton = make_skeleton(1);
    skeleton.rest_pose[0].scale = Vec3::splat(2.0);
    let resolved =
        LoadedClipSource::from_assets(Arc::new(loaded), source.skeleton_id, None).unwrap();
    let mut scratch = ClipSamplingScratch::default();
    for time in [0.0, 1.245, 3.876, 0.142, source.duration, -0.25] {
        let mut expected = PoseBuffer {
            transforms: skeleton.rest_pose.clone(),
        };
        let mut actual = PoseBuffer {
            transforms: skeleton.rest_pose.clone(),
        };
        source.sample(time, &skeleton, &mut expected).unwrap();
        resolved
            .sample(&skeleton, time, &mut actual, &mut scratch)
            .unwrap();
        assert!(
            expected.transforms[0]
                .translation
                .error(actual.transforms[0].translation)
                <= 0.001
        );
        assert!(
            expected.transforms[0]
                .rotation
                .error(actual.transforms[0].rotation)
                <= 0.001
        );
        assert_eq!(actual.transforms[0].scale, Vec3::splat(2.0));
        let expected_morph = source.tracks.resident().unwrap().morphs[0]
            .weights
            .sample(time);
        let actual_morph = resolved.clip.tracks.resident().unwrap().morphs[0]
            .weights
            .sample(time);
        assert!(expected_morph.error(actual_morph) <= 0.0001);
        let expected_motion = source.root_motion_delta(0.0, time);
        let actual_motion = resolved.root_motion_delta(0.0, time).unwrap();
        assert!(expected_motion.translation.error(actual_motion.translation) <= 0.001);
        assert!(expected_motion.rotation.error(actual_motion.rotation) <= 0.001);
    }
}

#[test]
fn per_track_error_overrides_and_diagnostics_are_explicit() {
    let source = source_clip();
    let mut settings = ClipCompressionSettings::default();
    settings.bone_tracks.insert(
        0,
        super::TransformErrorBounds {
            translation: 0.0,
            ..Default::default()
        },
    );
    settings.morph_tracks.insert("smile".into(), 0.0);
    let authored = acacia_binary::value::to_value(&settings).unwrap();
    let decoded: ClipCompressionSettings = acacia_binary::value::from_value(authored).unwrap();
    assert_eq!(decoded, settings);
    let packed = source.compressed(&settings).unwrap();
    assert!(
        !packed.tracks.resident().unwrap().bones[0]
            .translations
            .is_compressed()
    );
    assert!(
        packed.tracks.resident().unwrap().bones[0]
            .rotations
            .is_compressed()
    );
    assert!(
        !packed.tracks.resident().unwrap().morphs[0]
            .weights
            .is_compressed()
    );
    settings.bone_tracks.insert(40, Default::default());
    assert!(
        source
            .compressed(&settings)
            .unwrap_err()
            .to_string()
            .contains("bone 40")
    );
    settings.bone_tracks.remove(&40);
    settings.morph_tracks.insert("typo".into(), 0.1);
    assert!(
        source
            .compressed(&settings)
            .unwrap_err()
            .to_string()
            .contains("typo")
    );
    settings.morph_tracks.remove("typo");
    settings.default_morph = -1.0;
    assert!(
        source
            .compressed(&settings)
            .unwrap_err()
            .to_string()
            .contains("default_morph")
    );
    let mut malformed = source.clone();
    malformed.tracks.resident_mut().unwrap().bones[0].translations =
        AnimationCurve::new(vec![kf(0.0, Vec3::NAN)], InterpolationMode::Linear);
    assert!(
        malformed
            .compressed(&ClipCompressionSettings::default())
            .unwrap_err()
            .to_string()
            .contains("bone[0].translations")
    );
    let lossless = source
        .compressed(&ClipCompressionSettings::lossless())
        .unwrap();
    assert!(
        !lossless.tracks.resident().unwrap().bones[0]
            .translations
            .is_compressed()
    );
}
