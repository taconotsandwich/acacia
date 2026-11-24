use super::*;
use acacia_animation3d::AnimationClip3D;
use acacia_animation3d::skeleton::{BoneTransform, Skeleton};
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportPrimaryInput, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_file,
};
use std::collections::{BTreeMap, HashMap};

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

/// Import a clip whose `skeleton` names an imported skeleton with
/// `bone_names`, declared through import analysis as a project import is.
fn import_with_skeleton(bone_names: &[&str], compression: &str) -> Result<AnimationClip3D, String> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (clip_id, skeleton_id) = (AssetId::new(), AssetId::new());
    let path = root.join("clip.acaciadata");
    let header = format!("skeleton = \"{skeleton_id}\"\n{compression}");
    fs::write(&path, source(&header)).unwrap();
    let bones = bone_names.len();
    let skeleton = Skeleton::new(
        bone_names.iter().map(|name| name.to_string()).collect(),
        (0..bones).map(|bone| bone as i16 - 1).collect(),
        vec![BoneTransform::IDENTITY; bones],
        vec![glam::Mat4::IDENTITY; bones],
    );
    let object = root.join("skeleton-object");
    fs::write(
        &object,
        acacia_animation3d::asset_codec::encode(&skeleton).unwrap(),
    )
    .unwrap();
    let key = AssetKey::project("assets/clip.acaciadata").unwrap();
    let importer = AcaciaDataImporter::test_with_packages(false, true, false, false, false);
    let analysis = importer
        .analyze(
            &ImportAnalyzeRequest::new(
                clip_id,
                key.clone(),
                path.to_string_lossy().into_owned(),
                root.to_string_lossy().into_owned(),
                ImporterSettings::empty(),
                ImportTarget::default(),
                BTreeMap::from([
                    (key.clone(), clip_id),
                    (
                        AssetKey::project("assets/rig.fbx#skeleton.acaciadata").unwrap(),
                        skeleton_id,
                    ),
                ]),
            )
            .unwrap(),
        )
        .map_err(|error| error.to_string())?;
    assert_eq!(analysis.asset_dependencies(), [skeleton_id]);
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(clip_id, key, hash_file(&path).unwrap()).unwrap(),
        Vec::new(),
        vec![
            ImportAssetDependency::new(
                skeleton_id,
                Some(hash_file(&object).unwrap()),
                vec![skeleton_id.to_string()],
            )
            .unwrap(),
        ],
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            analysis.action_variant(),
            "acacia-import",
            "test",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let request = ImportExecuteRequest::new(
        identity,
        path.to_string_lossy().into_owned(),
        root.join("output").to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
    )
    .unwrap()
    .with_dependency_objects(HashMap::from([(skeleton_id, object)]))
    .unwrap();
    let result = importer
        .execute(&request, &mut ())
        .map_err(|error| error.to_string())?;
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    Ok(acacia_animation3d::asset_codec::decode(&bytes).unwrap())
}

#[test]
fn authored_clip_bakes_compression_and_explicit_lossless_track_overrides() {
    let mut decoded = Vec::new();
    for (compression, expected) in [
        ("", true),
        ("[compression.bone_tracks.hips]\ntranslation = 0.0", false),
    ] {
        let clip = import_with_skeleton(&["hips", "spine"], compression).unwrap();
        assert_eq!(
            clip.tracks.resident().unwrap().bones[0]
                .translations
                .is_compressed(),
            expected
        );
        decoded.push(clip);
    }
    for index in 0..1024 {
        let time = index as f32 / 1023.0;
        let error = (decoded[0].tracks.resident().unwrap().bones[0]
            .translations
            .sample(time)
            - decoded[1].tracks.resident().unwrap().bones[0]
                .translations
                .sample(time))
        .length();
        assert!(error <= 0.001, "{time}: {error}");
    }
}

#[test]
fn authored_overrides_naming_unknown_bones_or_absent_tracks_fail_on_the_field() {
    for (bone_names, compression, expected) in [
        (
            &["hips", "spine"][..],
            "[compression.bone_tracks.spine]\ntranslation = 0.0",
            r#"absent track bone "spine""#,
        ),
        (
            &["hips", "spine"],
            "[compression.bone_tracks.tail]\ntranslation = 0.0",
            r#"bone_tracks["tail"] names bone "tail", which the skeleton does not have"#,
        ),
        (
            &["hips", "spine"],
            "[compression.morph_tracks]\n\"Jaw/smile\" = 0.0",
            r#"morph_tracks["Jaw/smile"] names bone "Jaw", which the skeleton does not have"#,
        ),
        (
            &["hips", "spine"],
            "[compression.morph_tracks]\n\"spine/smile\" = 0.0",
            r#"absent track morph "spine/smile""#,
        ),
        (
            &["hips", "hips"],
            "[compression.bone_tracks.hips]\ntranslation = 0.0",
            r#"names bone "hips", which the skeleton has more than once"#,
        ),
    ] {
        let error = import_with_skeleton(bone_names, compression).unwrap_err();
        assert!(
            error.contains("compression: ") && error.contains(expected),
            "{error}"
        );
    }

    // A key the document cannot parse has no field yet: parsing names the source.
    let error =
        import_with_skeleton(&["hips"], "[compression.morph_tracks]\n\"a/b/c\" = 0.0").unwrap_err();
    assert!(
        error.contains("clip.acaciadata")
            && error.contains(r#"invalid morph compression key "a/b/c""#),
        "{error}"
    );
}

#[test]
fn authored_clips_without_a_skeleton_accept_only_clip_level_morph_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let smile = (0..128).fold(
        "[[morph_tracks]]\ntarget_name = \"smile\"\n[morph_tracks.weights]\n".to_string(),
        |text, index| {
            text + &format!(
                "[[morph_tracks.weights.keyframes]]\ntime = {}\nvalue = {}\n",
                index as f32 / 127.0,
                (index as f32 * 0.05).sin()
            )
        },
    );
    let import = |name: &str, compression: &str| -> Result<bool, String> {
        let path = dir.path().join(format!("{name}.acaciadata"));
        fs::write(&path, source(&format!("{smile}{compression}"))).unwrap();
        let request = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            path.to_string_lossy().into_owned(),
            dir.path().join(name).to_string_lossy().into_owned(),
            ImporterSettings::empty(),
        );
        let result = AcaciaDataImporter::test_with_packages(false, true, false, false, false)
            .execute(&request, &mut ())
            .map_err(|error| error.to_string())?;
        let bytes = fs::read(&result.outputs[0].output_path).unwrap();
        let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(&bytes).unwrap();
        Ok(clip.tracks.resident().unwrap().morphs[0]
            .weights
            .is_compressed())
    };
    assert_eq!(import("default", ""), Ok(true));
    assert_eq!(
        import("unscoped", "[compression.morph_tracks]\nsmile = 0.0"),
        Ok(false)
    );
    for (name, compression) in [
        ("bone", "[compression.bone_tracks.hips]\ntranslation = 0.0"),
        ("scoped", "[compression.morph_tracks]\n\"hips/smile\" = 0.0"),
    ] {
        let error = import(name, compression).unwrap_err();
        assert!(
            error.contains("compression: ") && error.contains("set `skeleton`"),
            "{error}"
        );
    }
}

#[test]
fn invalid_authored_compression_reports_the_field_and_setting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.acaciadata");
    fs::write(&path, source("[compression]\ndefault_morph = -1.0")).unwrap();
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        path.to_string_lossy().into_owned(),
        dir.path().join("output").to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
    );
    let error = AcaciaDataImporter::test_with_packages(false, true, false, false, false)
        .execute(&request, &mut ())
        .unwrap_err()
        .to_string();
    assert!(error.contains("compression: "), "{error}");
    assert!(error.contains("default_morph"), "{error}");
}

#[test]
fn authored_streaming_emits_lazy_segments_with_canonical_subasset_ids() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("streamed.acaciadata");
    fs::write(
        &path,
        source("[streaming]\nenabled = true\nsegment_seconds = 0.25"),
    )
    .unwrap();
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        path.to_string_lossy().into_owned(),
        dir.path().join("output").to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = AcaciaDataImporter::test_with_packages(false, true, false, false, false)
        .execute(&request, &mut ())
        .unwrap();
    assert_eq!(result.outputs.len(), 5);
    let primary = &result.outputs[0];
    let bytes = fs::read(&primary.output_path).unwrap();
    let clip: acacia_animation3d::AnimationClip3D =
        acacia_animation3d::asset_codec::decode(&bytes).unwrap();
    let acacia_animation3d::ClipTrackStorage::Segmented(index) = &clip.tracks else {
        panic!("segmented")
    };
    for reference in index.segments() {
        let output = result
            .outputs
            .iter()
            .find(|output| output.asset_id == reference.id)
            .unwrap();
        assert_eq!(
            request
                .subasset_id(output.subasset.as_ref().unwrap())
                .unwrap(),
            reference.id
        );
        assert!(
            !primary.dependencies.contains(&reference.id),
            "segment must not be an eager load dependency"
        );
        assert!(output.dependencies.is_empty());
        let _: acacia_animation3d::clip::streaming::ClipSegment =
            acacia_animation3d::asset_codec::decode(&fs::read(&output.output_path).unwrap())
                .unwrap();
    }
}

#[test]
fn invalid_authored_streaming_names_the_field_and_setting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid-stream.acaciadata");
    fs::write(
        &path,
        source("[streaming]\nenabled = true\nsegment_seconds = -0.25"),
    )
    .unwrap();
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        path.to_string_lossy().into_owned(),
        dir.path().join("output").to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
    );
    let error = AcaciaDataImporter::test_with_packages(false, true, false, false, false)
        .execute(&request, &mut ())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("streaming: ") && error.contains("segment_seconds"),
        "{error}"
    );
}

#[test]
fn authored_tags_and_sync_markers_reach_the_clip() {
    let clip = import_with_skeleton(
        &["root"],
        r#"
[[tags]]
name = "swing"
start_time = 0.25
end_time = 0.5
payload = { Map = { strength = { Float = 2.0 } } }

[[tags]]
name = "plain"
start_time = 0.0
end_time = 1.0

[[sync_markers]]
name = "foot"
time = 0.5
"#,
    )
    .unwrap();
    assert_eq!(clip.tags.len(), 2);
    assert_eq!(clip.tags[0].name, "swing");
    assert_eq!(clip.tags[0].end_time, 0.5);
    assert!(matches!(
        &clip.tags[0].payload,
        acacia_animation3d::TagPayload::Map(values) if values.contains_key("strength")
    ));
    assert!(matches!(
        clip.tags[1].payload,
        acacia_animation3d::TagPayload::None
    ));
    assert_eq!(clip.sync_markers.len(), 1);
    assert_eq!(clip.sync_markers[0].name, "foot");
    assert_eq!(clip.sync_markers[0].time, 0.5);
}

#[test]
fn invalid_authored_events_name_the_field() {
    for (document, field) in [
        (
            "[[tags]]\nname = \" \"\nstart_time = 0.0\nend_time = 1.0\n",
            "tags[0].name",
        ),
        (
            "[[tags]]\nname = \"swing\"\nstart_time = 0.5\nend_time = 0.25\n",
            "tags[0].end_time",
        ),
        (
            "[[sync_markers]]\nname = \"\"\ntime = 0.5\n",
            "sync_markers[0].name",
        ),
    ] {
        let error = import_with_skeleton(&["root"], document).unwrap_err();
        assert!(error.contains(field), "{field}: {error}");
    }
}
