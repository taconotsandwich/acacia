use super::*;
use acacia_animation3d::{AnimationClip3D, ClipCompressionSettings};
use acacia_core::Matrix4x4;
use acacia_core::engine::ToGlam;
use acacia_curve::{CurveInterpolation, CurveKey};

#[test]
fn emitted_clip_keeps_quantized_storage_through_runtime_decode() {
    let mut doc = rigged_document();
    doc.animations.truncate(1);
    doc.animations[0].bone_tracks[0].translations = (0..128)
        .map(|index| {
            let time = index as f32 / 127.0;
            CurveKey::new(time, Vector3::new(time.sin(), time.cos(), 0.0))
        })
        .collect();
    let read_clip = |settings: &ModelImportSettings| {
        let emitted = emit(&doc, settings);
        let outputs = by_subasset(&emitted.result);
        let clip = outputs["animation/0.acaciadata"];
        let bytes = std::fs::read(&clip.output_path).unwrap();
        let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(&bytes).unwrap();
        (clip, bytes.len())
    };
    let settings = no_lod_settings();
    let (packed, packed_size) = read_clip(&settings);
    assert!(acacia_curve::engine::curve_is_compressed(
        &acacia_animation3d::engine::clip_tracks(&packed)
            .resident()
            .unwrap()
            .bones[0]
            .translations
    ));
    let (lossless, lossless_size) = read_clip(&ModelImportSettings {
        animation_compression: ClipCompressionSettings::lossless(),
        ..settings
    });
    assert!(!acacia_curve::engine::curve_is_compressed(
        &acacia_animation3d::engine::clip_tracks(&lossless)
            .resident()
            .unwrap()
            .bones[0]
            .translations
    ));
    assert!(packed_size < lossless_size);
    for sample in 0..1024 {
        let time = sample as f32 / 1023.0;
        let error = (acacia_animation3d::engine::clip_tracks(&packed)
            .resident()
            .unwrap()
            .bones[0]
            .translations
            .sample(time)
            - acacia_animation3d::engine::clip_tracks(&lossless)
                .resident()
                .unwrap()
                .bones[0]
                .translations
                .sample(time))
        .length();
        assert!(error <= 0.001, "{time}: {error}");
    }
}

#[test]
fn model_overrides_apply_to_sparse_clips_without_hiding_unknown_tracks() {
    use acacia_animation3d::TransformErrorBounds;
    use acacia_model_import::ModelMorphTrack;

    let mut doc = rigged_document();
    doc.animations[1].bone_tracks[0].bone_index = 1;
    doc.animations[1].morph_tracks.push(ModelMorphTrack {
        target_name: "smile".into(),
        target_bone_index: 0,
        weights: (0..128)
            .map(|index| CurveKey::new(index as f32 / 127.0, index as f32 / 127.0))
            .collect(),
        interpolation: CurveInterpolation::Linear,
    });
    let mut settings = no_lod_settings();
    settings.animation_compression.bone_tracks.insert(
        "spine".into(),
        TransformErrorBounds {
            translation: 0.0,
            ..Default::default()
        },
    );
    settings
        .animation_compression
        .morph_tracks
        .insert("root/smile".parse().unwrap(), 0.0);
    let emitted = emit(&doc, &settings);
    let outputs = by_subasset(&emitted.result);
    let bytes = std::fs::read(&outputs["animation/1.acaciadata"].output_path).unwrap();
    let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(&bytes).unwrap();
    assert!(!acacia_curve::engine::curve_is_compressed(
        &acacia_animation3d::engine::clip_tracks(&clip)
            .resident()
            .unwrap()
            .morphs[0]
            .weights
    ));

    let output = tempfile::tempdir().unwrap();
    let ctx = execute_request(AssetId::new(), output.path());
    let rejected = |bone: Option<&str>, morph: Option<&str>| {
        let mut settings = settings.clone();
        if let Some(bone) = bone {
            let bone_tracks = &mut settings.animation_compression.bone_tracks;
            bone_tracks.insert(bone.into(), Default::default());
        }
        if let Some(morph) = morph {
            let morph_tracks = &mut settings.animation_compression.morph_tracks;
            morph_tracks.insert(morph.parse().unwrap(), 0.0);
        }
        emit_model(&ctx, &doc, &settings, &PassthroughEncoder)
            .unwrap_err()
            .to_string()
    };
    for (error, expected) in [
        (rejected(Some("42"), None), r#"bone_tracks["42"] names bone "42""#),
        (
            rejected(None, Some("Jaw/smile")),
            r#"morph_tracks["Jaw/smile"] names bone "Jaw""#,
        ),
        (rejected(None, Some("missing")), r#"absent track morph "missing""#),
        (rejected(None, Some("root/frown")), r#"absent track morph "root/frown""#),
    ] {
        assert!(error.contains("Hero.fbx") && error.contains(expected), "{error}");
    }
}

/// A bone override keeps applying to its bone after a re-import inserts a
/// bone ahead of it and so shifts every later bone index.
#[test]
fn bone_override_follows_its_bone_when_reimport_inserts_a_bone() {
    use acacia_animation3d::TransformErrorBounds;

    let animated_rig = |bone_names: &[&str]| {
        let bones = bone_names.len();
        let mut doc = rigged_document();
        doc.skeleton = Some(ModelSkeleton {
            bone_names: bone_names.iter().map(|name| name.to_string()).collect(),
            parent_indices: (0..bones).map(|bone| bone as i16 - 1).collect(),
            rest_pose: vec![acacia_core::NodePose3D::IDENTITY; bones],
            inverse_bind_matrices: vec![Matrix4x4::IDENTITY.to_glam(); bones],
            model_node_indices: (0..bones).map(|bone| (bone == 0).then_some(0)).collect(),
            model_node_import_scales: vec![1.0; bones],
        });
        doc.animations.truncate(1);
        let template = doc.animations[0].bone_tracks[0].clone();
        doc.animations[0].bone_tracks = (0..bones)
            .map(|bone| ModelBoneTrack {
                bone_index: bone as u16,
                translations: (0..128)
                    .map(|index| {
                        let time = index as f32 / 127.0;
                        CurveKey::new(time, Vector3::new((time * (bone + 1) as f32).sin(), time.cos(), 0.0))
                    })
                    .collect(),
                ..template.clone()
            })
            .collect();
        doc
    };
    let mut settings = no_lod_settings();
    settings.animation_compression.bone_tracks.insert(
        "spine".into(),
        TransformErrorBounds {
            translation: 0.0,
            ..Default::default()
        },
    );
    let compressed_translations = |doc: &ModelDocument| {
        let emitted = emit(doc, &settings);
        let bytes = std::fs::read(&by_subasset(&emitted.result)["animation/0.acaciadata"].output_path).unwrap();
        let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(&bytes).unwrap();
        let bone_names = &doc.skeleton.as_ref().unwrap().bone_names;
        acacia_animation3d::engine::clip_tracks(&clip)
            .resident()
            .unwrap()
            .bones
            .iter()
            .map(|track| {
                (
                    bone_names[usize::from(track.bone_index)].clone(),
                    acacia_curve::engine::curve_is_compressed(&track.translations),
                )
            })
            .collect::<Vec<_>>()
    };
    let expected = |tracks: &[(&str, bool)]| {
        tracks
            .iter()
            .map(|(bone, compressed)| (bone.to_string(), *compressed))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        compressed_translations(&animated_rig(&["root", "spine"])),
        expected(&[("root", true), ("spine", false)])
    );
    assert_eq!(
        compressed_translations(&animated_rig(&["root", "hip", "spine"])),
        expected(&[("root", true), ("hip", true), ("spine", false)])
    );
}

#[test]
fn every_model_clip_emits_its_own_lazy_segment_outputs() {
    let doc = rigged_document();
    let mut settings = no_lod_settings();
    settings.animation_streaming.enabled = true;
    settings.animation_streaming.segment_seconds = 0.5;
    let emitted = emit(&doc, &settings);
    let outputs = by_subasset(&emitted.result);
    let mut segment_ids = std::collections::HashSet::new();
    for clip_number in 0..2 {
        let output = outputs[&format!("animation/{clip_number}.acaciadata")];
        let bytes = std::fs::read(&output.output_path).unwrap();
        let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(&bytes).unwrap();
        let acacia_animation3d::ClipTrackStorage::Segmented(index) = acacia_animation3d::engine::clip_tracks(&clip)
        else {
            panic!("segmented")
        };
        assert_eq!(index.segments().len(), 2);
        for reference in index.segments() {
            assert!(segment_ids.insert(reference.id));
            let segment = emitted
                .result
                .outputs
                .iter()
                .find(|output| output.asset_id == reference.id)
                .unwrap();
            let fragment = segment.subasset.as_deref().unwrap();
            assert!(fragment.starts_with(&format!("animation/{clip_number}/segment/")));
            assert_eq!(AssetId::subasset(emitted.asset_id, fragment), reference.id);
            assert!(!output.dependencies.contains(&reference.id));
            assert!(segment.dependencies.is_empty());
            let _: acacia_animation3d::clip::streaming::ClipSegment =
                acacia_animation3d::asset_codec::decode(&std::fs::read(&segment.output_path).unwrap()).unwrap();
        }
    }
}
