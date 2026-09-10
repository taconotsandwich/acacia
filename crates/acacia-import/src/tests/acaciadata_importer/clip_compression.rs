use super::*;

fn source(compression: &str) -> String {
    let keys: String = (0..128)
        .map(|index| {
            let time = index as f32 / 127.0;
            format!(
                "[[tracks.translations.keyframes]]\ntime = {time}\nvalue = [{}, {}, 0.0]\n",
                time.sin(),
                time.cos()
            )
        })
        .collect();
    format!(
        r#"type = "acacia.animation3d.animationclip3d"
schema = "acacia.animation_clip_3d.v1"
duration = 1.0
sample_rate = 127.0
{compression}
[[tracks]]
bone_index = 0
[tracks.translations]
interpolation = "Linear"
{keys}
[tracks.rotations]
interpolation = "Linear"
[[tracks.rotations.keyframes]]
time = 0.0
value = [0.0, 0.0, 0.0, 1.0]
[tracks.scales]
interpolation = "Linear"
[[tracks.scales.keyframes]]
time = 0.0
value = [1.0, 1.0, 1.0]
"#
    )
}

#[test]
fn authored_clip_bakes_compression_and_explicit_lossless_track_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let mut decoded = Vec::new();
    for (name, compression, expected) in [
        ("packed", "", true),
        (
            "lossless",
            "[compression.bone_tracks.\"0\"]\ntranslation = 0.0",
            false,
        ),
    ] {
        let path = dir.path().join(format!("{name}.acaciadata"));
        fs::write(&path, source(compression)).unwrap();
        let request = crate::test_support::execute_request(
            AssetId::new(),
            path.to_string_lossy().into_owned(),
            dir.path().join(name).to_string_lossy().into_owned(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = AcaciaDataImporter::for_packages(false, true)
            .execute(&request, &mut ())
            .unwrap();
        let bytes = fs::read(&result.outputs[0].output_path).unwrap();
        let clip: acacia_animation3d::AnimationClip3D =
            acacia_animation3d::asset_codec::decode(&bytes).unwrap();
        assert_eq!(clip.tracks[0].translations.is_compressed(), expected);
        decoded.push(clip);
    }
    for index in 0..1024 {
        let time = index as f32 / 1023.0;
        let error = (decoded[0].tracks[0].translations.sample(time)
            - decoded[1].tracks[0].translations.sample(time))
        .length();
        assert!(error <= 0.001, "{time}: {error}");
    }
}

#[test]
fn invalid_authored_compression_reports_the_source_and_setting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.acaciadata");
    fs::write(&path, source("[compression]\ndefault_morph = -1.0")).unwrap();
    let request = crate::test_support::execute_request(
        AssetId::new(),
        path.to_string_lossy().into_owned(),
        dir.path().join("output").to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
    );
    let error = AcaciaDataImporter::for_packages(false, true, false, false)
        .execute(&request, &mut ())
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid.acaciadata"), "{error}");
    assert!(error.contains("default_morph"), "{error}");
}
