use std::sync::Arc;

use super::*;
use crate::clip::{AnimationClip3D, AnimationClipLoader3D, BoneTrack, LoopMode, RootMotionTrack};
use crate::{
    AnimationCurve, BoneTransform, ClipSamplingScratch, ClipSource, InterpolationMode, Keyframe,
    MorphTrack, PoseBuffer, Skeleton,
};
use acacia_loader::AssetServer;
use glam::{Mat4, Quat, Vec3};

fn fixture(mode: InterpolationMode) -> (Arc<Skeleton>, AnimationClip3D) {
    let skeleton = Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    let vector = AnimationCurve::new(
        (0..129)
            .map(|i| {
                let t = i as f32 / 32.0;
                Keyframe {
                    time: t,
                    value: Vec3::new(t.sin(), t.cos(), t * 0.25),
                }
            })
            .collect(),
        mode,
    );
    let rotation = AnimationCurve::new(
        (0..129)
            .map(|i| {
                let t = i as f32 / 32.0;
                Keyframe {
                    time: t,
                    value: Quat::from_rotation_y(t * 0.2),
                }
            })
            .collect(),
        mode,
    );
    let morph = AnimationCurve::new(
        (0..129)
            .map(|i| {
                let t = i as f32 / 32.0;
                Keyframe {
                    time: t,
                    value: t.sin(),
                }
            })
            .collect(),
        mode,
    );
    let mut clip = AnimationClip3D::new(AssetId::NIL, 4.0, 32.0);
    let tracks = clip.tracks.resident_mut().unwrap();
    tracks.bones.push(BoneTrack {
        bone_index: 0,
        translations: vector.clone(),
        rotations: rotation.clone(),
        scales: AnimationCurve::new(Vec::new(), mode),
    });
    tracks.morphs.push(MorphTrack {
        target_name: "smile".into(),
        weights: morph,
    });
    clip.root_motion = Some(RootMotionTrack {
        translations: vector,
        rotations: rotation,
    });
    (
        Arc::new(skeleton),
        clip.compressed(&Default::default()).unwrap(),
    )
}

#[test]
fn runtime_streams_only_requested_segments_and_matches_resident_sampling() {
    for mode in [
        InterpolationMode::Step,
        InterpolationMode::Linear,
        InterpolationMode::CubicSpline,
    ] {
        for loop_mode in [LoopMode::Once, LoopMode::Loop, LoopMode::PingPong] {
            let (skeleton, mut source) = fixture(mode);
            source.loop_mode = loop_mode;
            let id = AssetId::new();
            let baked = source.segmented(id, "", 0.4).unwrap();
            assert_eq!(baked.segments.len(), 10);
            let again = source.segmented(id, "", 0.4).unwrap();
            assert!(
                baked
                    .segments
                    .iter()
                    .zip(&again.segments)
                    .all(|(a, b)| a.id == b.id && a.bytes == b.bytes)
            );
            let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
                panic!("segmented")
            };
            assert!(baked.clip.tracks.resident().is_err());
            let mut server = AssetServer::new();
            server.register_loader(AnimationClipLoader3D);
            server.register_loader(ClipSegmentLoader);
            let manifest = crate::test_assets::load(&mut server, id, &baked.clip);
            assert!(manifest.get().is_some());
            assert!(
                baked
                    .segments
                    .iter()
                    .all(|s| server.get_handle::<ClipSegment>(s.id).is_none()),
                "loading metadata must not eagerly load segments"
            );
            let mut scratch = ClipSamplingScratch::default();
            let mut actual = PoseBuffer::from_rest_pose(&skeleton);
            let mut expected = actual.clone();
            // Keys sit on 1/32 s: half steps hit every key time, every midpoint
            // between keys, the clip end and times outside the clip.
            for sample in 0..1024 {
                let time = ((sample * 179) % 1024) as f32 / 64.0 - 4.0;
                let wrapped = source.wrap_time(time);
                let reference = index.at(wrapped).unwrap();
                let segment = baked
                    .segments
                    .iter()
                    .find(|s| s.id == reference.id)
                    .unwrap();
                drop(server.load_from_bytes::<ClipSegment>(segment.id, &segment.bytes));
                scratch.streams.begin_frame();
                let loaded = ClipSource::from(id).resolve(&server, AssetId::NIL).unwrap();
                loaded
                    .sample(&skeleton, time, &mut actual, &mut scratch)
                    .unwrap();
                source.sample(time, &skeleton, &mut expected).unwrap();
                assert_eq!(
                    actual.transforms, expected.transforms,
                    "{mode:?}/{loop_mode:?} at {time}"
                );
                let tracks = loaded
                    .clip
                    .resolve_tracks(Some(&server), time, &mut scratch.streams)
                    .unwrap();
                assert_eq!(
                    tracks.tracks().morphs[0].weights.sample(wrapped).to_bits(),
                    source.tracks.resident().unwrap().morphs[0]
                        .weights
                        .sample(wrapped)
                        .to_bits()
                );
                assert!(
                    tracks.tracks().bones[0].translations.len()
                        < source.tracks.resident().unwrap().bones[0]
                            .translations
                            .len()
                );
                let delta = loaded.root_motion_delta(time - 8.25, time).unwrap();
                let expected_delta = source.root_motion_delta(time - 8.25, time);
                assert_eq!(delta.translation, expected_delta.translation);
                assert_eq!(delta.rotation, expected_delta.rotation);
                scratch.streams.finish_frame();
                assert_eq!(scratch.streams.active_requests(), 1);
            }
        }
    }
}

#[test]
fn segment_loader_rejects_corruption_and_manifest_mismatches() {
    let (_, source) = fixture(InterpolationMode::CubicSpline);
    let id = AssetId::new();
    let baked = source.segmented(id, "", 0.5).unwrap();
    let bytes = &baked.segments[0].bytes;
    let loader = ClipSegmentLoader;
    for end in 0..bytes.len() {
        assert!(
            loader
                .load(&bytes[..end], &mut LoadContext::new(id))
                .is_err(),
            "prefix {end}"
        );
    }
    let segment = loader.load(bytes, &mut LoadContext::new(id)).unwrap();
    for corrupt in [0, 1, 2, 3] {
        let mut bad = segment.clone();
        match corrupt {
            0 => bad.magic = 0,
            1 => bad.version += 1,
            2 => bad.end = bad.start,
            _ => bad.tracks.bones.push(bad.tracks.bones[0].clone()),
        }
        assert!(
            loader
                .load(
                    &crate::asset_codec::encode(&bad).unwrap(),
                    &mut LoadContext::new(id)
                )
                .is_err()
        );
    }
    let ClipTrackStorage::Segmented(index) = &baked.clip.tracks else {
        panic!("segmented")
    };
    let mut bad = index.clone();
    bad.segments[1].start += 0.1;
    assert!(bad.validate(source.duration).is_err());
    let mut bad = index.clone();
    bad.segments[1].id = bad.segments[0].id;
    assert!(bad.validate(source.duration).is_err());
    let mut bad = baked.clip.clone();
    bad.version += 1;
    assert!(
        AnimationClipLoader3D
            .load(
                &crate::asset_codec::encode(&bad).unwrap(),
                &mut LoadContext::new(id)
            )
            .is_err()
    );
    for seconds in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::MIN_POSITIVE] {
        assert!(source.segmented(id, "", seconds).is_err());
    }
    assert!(source.segmented(AssetId::NIL, "", 1.0).is_err());
    assert!(baked.clip.segmented(id, "", 1.0).is_err());
}

#[test]
fn sampling_refuses_a_different_payload_with_the_same_asset_id() {
    let (skeleton, source) = fixture(InterpolationMode::Linear);
    let id = AssetId::new();
    let baked = source.segmented(id, "", 1.0).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    server.register_loader(ClipSegmentLoader);
    let _clip = crate::test_assets::load(&mut server, id, &baked.clip);
    let _wrong =
        server.load_from_bytes::<ClipSegment>(baked.segments[0].id, &baked.segments[1].bytes);
    let loaded = ClipSource::from(id).resolve(&server, AssetId::NIL).unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);
    let error = loaded
        .sample(
            &skeleton,
            0.5,
            &mut pose,
            &mut ClipSamplingScratch::default(),
        )
        .unwrap_err();
    assert!(error.to_string().contains("does not match"));
}
