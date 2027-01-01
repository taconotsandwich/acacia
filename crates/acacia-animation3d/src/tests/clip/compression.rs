use acacia_curve::{Curve, CurveInterpolation};
use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::clip::MorphTrackKey;
use crate::clip::acl_curve::{AclCurveValue, CurveCompressionError};
use crate::morph::scoped_morph_target_name;
use crate::{ClipCompressionSettings, ClipSamplingScratch, LoadedClipSource, MorphTrack};

fn source_clip() -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(AssetId::new(), 127.0 / 30.0, 30.0);
    let translations = Curve::new(
        (0..128)
            .map(|i| {
                let t = i as f32 / 30.0;
                kf(t, Vector3::new(t * 0.3, t.sin(), 0.0))
            })
            .collect(),
        CurveInterpolation::Linear,
    )
    .unwrap();
    let rotations = Curve::new(
        (0..128)
            .map(|i| {
                let t = i as f32 / 30.0;
                kf(t, Quaternion::create_from_axis_angle(Vector3::UNIT_Y, t * 0.1))
            })
            .collect(),
        CurveInterpolation::Linear,
    )
    .unwrap();
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: translations.clone(),
        rotations: rotations.clone(),
        scales: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
    });
    clip.tracks.resident_mut().unwrap().morphs.push(MorphTrack {
        target_name: "smile".into(),
        weights: Curve::new(
            (0..128).map(|i| kf(i as f32 / 30.0, (i as f32 * 0.02).sin())).collect(),
            CurveInterpolation::CubicSpline,
        )
        .unwrap(),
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
    let settings = ClipCompressionSettings::default().resolve(&[]).unwrap();
    let packed = source.compressed(&settings).unwrap();
    assert!(acacia_curve::engine::curve_is_compressed(
        &packed.tracks.resident().unwrap().bones[0].translations
    ));
    assert!(acacia_curve::engine::curve_is_compressed(
        &packed.tracks.resident().unwrap().bones[0].rotations
    ));
    assert!(acacia_curve::engine::curve_is_compressed(
        &packed.tracks.resident().unwrap().morphs[0].weights
    ));
    assert!(packed.tracks.resident().unwrap().bones[0].scales.is_empty());
    assert!(!acacia_curve::engine::curve_is_compressed(
        &source.tracks.resident().unwrap().bones[0].translations
    ));
    let raw_bytes = crate::asset_codec::encode(&source).unwrap();
    let bytes = crate::asset_codec::encode(&packed).unwrap();
    assert!(bytes.len() < raw_bytes.len());
    let mut context = LoadContext::new(AssetId::new());
    let loaded = AnimationClip3DLoader.load(&bytes, &mut context).unwrap();
    assert!(acacia_curve::engine::curve_is_compressed(
        &loaded.tracks.resident().unwrap().bones[0].translations
    ));
    let mut skeleton = make_skeleton(1);
    skeleton.rest_pose[0].scale = Vector3::splat(2.0).to_glam();
    let skeleton = Arc::new(skeleton);
    let resolved = LoadedClipSource::from_assets(Arc::new(loaded), source.skeleton_id, None).unwrap();
    let mut scratch = ClipSamplingScratch::default();
    for time in [0.0, 1.245, 3.876, 0.142, source.duration, -0.25] {
        let mut expected = PoseBuffer {
            transforms: skeleton.rest_pose.clone(),
        };
        let mut actual = PoseBuffer {
            transforms: skeleton.rest_pose.clone(),
        };
        source.sample(time, &skeleton, &mut expected).unwrap();
        resolved.sample(&skeleton, time, &mut actual, &mut scratch).unwrap();
        assert!(
            expected.transforms[0]
                .translation
                .to_script()
                .error(actual.transforms[0].translation.to_script())
                <= 0.001
        );
        assert!(
            expected.transforms[0]
                .rotation
                .to_script()
                .error(actual.transforms[0].rotation.to_script())
                <= 0.001
        );
        assert_eq!(actual.transforms[0].scale, Vector3::splat(2.0).to_glam());
        let expected_morph = source.tracks.resident().unwrap().morphs[0].weights.sample(time);
        let actual_morph = resolved.clip.tracks.resident().unwrap().morphs[0].weights.sample(time);
        assert!(expected_morph.error(actual_morph) <= 0.0001);
        let expected_motion = source.root_motion_delta(0.0, time);
        let actual_motion = resolved.root_motion_delta(0.0, time).unwrap();
        assert!(
            expected_motion
                .translation
                .to_script()
                .error(actual_motion.translation.to_script())
                <= 0.001
        );
        assert!(
            expected_motion
                .rotation
                .to_script()
                .error(actual_motion.rotation.to_script())
                <= 0.001
        );
    }
}

#[test]
fn per_track_error_overrides_and_diagnostics_are_explicit() {
    let source = source_clip();
    let bones = make_skeleton(2).bone_names;
    let mut settings = ClipCompressionSettings::default();
    settings.bone_tracks.insert(
        "bone_0".into(),
        super::TransformErrorBounds {
            translation: 0.0,
            ..Default::default()
        },
    );
    settings.morph_tracks.insert("smile".parse().unwrap(), 0.0);
    let authored = acacia_binary::value::to_value(&settings).unwrap();
    let decoded: ClipCompressionSettings = acacia_binary::value::from_value(authored).unwrap();
    assert_eq!(decoded, settings);
    let packed = source.compressed(&settings.resolve(&bones).unwrap()).unwrap();
    assert!(!acacia_curve::engine::curve_is_compressed(
        &packed.tracks.resident().unwrap().bones[0].translations
    ));
    assert!(acacia_curve::engine::curve_is_compressed(
        &packed.tracks.resident().unwrap().bones[0].rotations
    ));
    assert!(!acacia_curve::engine::curve_is_compressed(
        &packed.tracks.resident().unwrap().morphs[0].weights
    ));
    settings.bone_tracks.insert("bone_40".into(), Default::default());
    let error = settings.resolve(&bones).unwrap_err();
    assert!(
        matches!(
            error,
            ClipCompressionError::UnknownBone { ref setting, ref bone }
                if setting == r#"bone_tracks["bone_40"]"# && bone == "bone_40"
        ),
        "{error}"
    );
    settings.bone_tracks.remove("bone_40");
    settings.bone_tracks.insert("bone_1".into(), Default::default());
    let error = source.compressed(&settings.resolve(&bones).unwrap()).unwrap_err();
    assert!(
        matches!(error, ClipCompressionError::UnknownTrack(ref track) if track == r#"bone "bone_1""#),
        "{error}"
    );
    settings.bone_tracks.remove("bone_1");
    let typo: MorphTrackKey = "typo".parse().unwrap();
    settings.morph_tracks.insert(typo.clone(), 0.1);
    assert!(matches!(
        source.compressed(&settings.resolve(&bones).unwrap()),
        Err(ClipCompressionError::UnknownTrack(ref track)) if track == r#"morph "typo""#
    ));
    settings.morph_tracks.remove(&typo);
    settings.default_morph = -1.0;
    assert!(matches!(
        settings.resolve(&bones),
        Err(ClipCompressionError::InvalidLimit(ref path)) if path == "default_morph"
    ));
    let mut malformed = source.clone();
    malformed.tracks.resident_mut().unwrap().bones[0].translations = acacia_curve::engine::curve_from_unchecked_keys(
        vec![kf(0.0, Vector3::splat(f32::NAN))],
        CurveInterpolation::Linear,
    );
    assert!(matches!(
        malformed.compressed(&Default::default()),
        Err(ClipCompressionError::Curve {
            ref track,
            source: CurveCompressionError::InvalidCurve(_),
        }) if track == "bone[0].translations"
    ));
    let lossless = source
        .compressed(&ClipCompressionSettings::lossless().resolve(&[]).unwrap())
        .unwrap();
    assert!(!acacia_curve::engine::curve_is_compressed(
        &lossless.tracks.resident().unwrap().bones[0].translations
    ));
}

#[test]
fn morph_keys_have_one_reading_and_scoped_overrides_resolve_by_bone_name() {
    for (text, bone, target) in [
        ("smile", None, "smile"),
        ("Head/smile", Some("Head"), "smile"),
        (r"rig\/Head/brow\\up", Some("rig/Head"), r"brow\up"),
    ] {
        let key: MorphTrackKey = text.parse().unwrap();
        assert_eq!(
            key,
            MorphTrackKey {
                bone: bone.map(Into::into),
                target: target.into(),
            }
        );
        assert_eq!(key.to_string(), text);
    }
    for text in ["", "/smile", "Head/", "a/b/c", r"Head\smile", r"smile\"] {
        let error = text.parse::<MorphTrackKey>().unwrap_err();
        assert!(
            matches!(error, ClipCompressionError::InvalidMorphKey(ref key) if key == text),
            "{error}"
        );
    }
    let authored = acacia_binary::Value::Table(BTreeMap::from([(
        "morph_tracks".into(),
        acacia_binary::Value::Table(BTreeMap::from([("a/b/c".into(), acacia_binary::Value::Float(0.0))])),
    )]));
    let error = acacia_binary::value::from_value::<ClipCompressionSettings>(authored)
        .unwrap_err()
        .to_string();
    assert!(error.contains("a/b/c"), "{error}");

    let mut source = source_clip();
    source.tracks.resident_mut().unwrap().morphs[0].target_name = scoped_morph_target_name(1, "smile");
    let mut settings = ClipCompressionSettings::default();
    settings.morph_tracks.insert("Head/smile".parse().unwrap(), 0.0);
    let names = |bones: &[&str]| bones.iter().map(|bone| bone.to_string()).collect::<Vec<_>>();
    let packed = source
        .compressed(&settings.resolve(&names(&["Root", "Head"])).unwrap())
        .unwrap();
    assert!(!acacia_curve::engine::curve_is_compressed(
        &packed.tracks.resident().unwrap().morphs[0].weights
    ));
    // The key follows Head to its new index, which this clip does not animate.
    let error = source
        .compressed(&settings.resolve(&names(&["Root", "Neck", "Head"])).unwrap())
        .unwrap_err();
    assert!(
        matches!(error, ClipCompressionError::UnknownTrack(ref track) if track == r#"morph "Head/smile""#),
        "{error}"
    );
    let error = settings.resolve(&names(&["Root", "Head", "Head"])).unwrap_err();
    assert!(
        matches!(
            error,
            ClipCompressionError::AmbiguousBone { ref setting, ref bone }
                if setting == r#"morph_tracks["Head/smile"]"# && bone == "Head"
        ),
        "{error}"
    );
    let error = settings.resolve(&names(&["Root"])).unwrap_err();
    assert!(
        matches!(
            error,
            ClipCompressionError::UnknownBone { ref setting, ref bone }
                if setting == r#"morph_tracks["Head/smile"]"# && bone == "Head"
        ),
        "{error}"
    );
    settings.morph_tracks.clear();
    let invalid_key = MorphTrackKey {
        bone: None,
        target: scoped_morph_target_name(1, "smile"),
    };
    let expected_key = invalid_key.to_string();
    settings.morph_tracks.insert(invalid_key, 0.0);
    let error = settings.resolve(&names(&["Root", "Head"])).unwrap_err();
    assert!(
        matches!(error, ClipCompressionError::InvalidMorphKey(ref key) if key == &expected_key),
        "{error}"
    );
}
