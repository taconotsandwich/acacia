use super::*;
use acacia_animation3d::{AnimationClip3D, ClipCompressionSettings};

#[test]
fn emitted_clip_keeps_quantized_storage_through_runtime_decode() {
    let mut doc = rigged_document();
    doc.animations.truncate(1);
    doc.animations[0].bone_tracks[0].translations = (0..128)
        .map(|index| {
            let time = index as f32 / 127.0;
            ModelKeyframe {
                time,
                value: Vec3::new(time.sin(), time.cos(), 0.0),
            }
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
    assert!(packed.tracks[0].translations.is_compressed());
    let (lossless, lossless_size) = read_clip(&ModelImportSettings {
        animation_compression: ClipCompressionSettings::lossless(),
        ..settings
    });
    assert!(!lossless.tracks[0].translations.is_compressed());
    assert!(packed_size < lossless_size);
    for sample in 0..1024 {
        let time = sample as f32 / 1023.0;
        let error = (packed.tracks[0].translations.sample(time)
            - lossless.tracks[0].translations.sample(time))
        .length();
        assert!(error <= 0.001, "{time}: {error}");
    }
}

#[test]
fn model_overrides_apply_to_sparse_clips_without_hiding_unknown_tracks() {
    use acacia_animation3d::{TransformErrorBounds, scoped_morph_target_name};
    use acacia_model_import::ModelMorphTrack;

    let mut doc = rigged_document();
    doc.animations[1].bone_tracks[0].bone_index = 1;
    doc.animations[1].morph_tracks.push(ModelMorphTrack {
        target_name: "smile".into(),
        target_bone_index: 0,
        weights: (0..128)
            .map(|index| ModelKeyframe {
                time: index as f32 / 127.0,
                value: index as f32 / 127.0,
            })
            .collect(),
        interpolation: ModelInterpolation::Linear,
    });
    let mut settings = no_lod_settings();
    settings.animation_compression.bone_tracks.insert(
        1,
        TransformErrorBounds {
            translation: 0.0,
            ..Default::default()
        },
    );
    settings
        .animation_compression
        .morph_tracks
        .insert(scoped_morph_target_name(0, "smile"), 0.0);
    let emitted = emit(&doc, &settings);
    let outputs = by_subasset(&emitted.result);
    let bytes = std::fs::read(&outputs["animation/1.acaciadata"].output_path).unwrap();
    let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(&bytes).unwrap();
    assert!(!clip.morph_tracks[0].weights.is_compressed());

    let output = tempfile::tempdir().unwrap();
    let ctx = execute_request(AssetId::new(), output.path());
    settings
        .animation_compression
        .bone_tracks
        .insert(42, Default::default());
    let error = emit_model(&ctx, &doc, &settings, &PassthroughEncoder)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Hero.fbx") && error.contains("bone 42"),
        "{error}"
    );
    settings.animation_compression.bone_tracks.remove(&42);
    settings
        .animation_compression
        .morph_tracks
        .insert("missing".into(), 0.0);
    let error = emit_model(&ctx, &doc, &settings, &PassthroughEncoder)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("morph") && error.contains("missing"),
        "{error}"
    );
}
