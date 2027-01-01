use acacia_core::engine::ToGlam;
use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_animation_core::LoopMode;
use acacia_benchmark_support::allocations_during;
use acacia_core::playback::PlaybackHandle;
use acacia_core::{AssetId, Matrix4x4, Quaternion, Vector3};
use acacia_curve::engine::{curve_from_compressed, curve_from_unchecked_keys};
use acacia_curve::{Curve, CurveBacking, CurveExtrapolation, CurveInterpolation, CurveKey, CurveValue};
use acacia_loader::{AssetError, AssetLoader, AssetServer, LoadContext};

use super::*;
use crate::clip::{AnimationClip3D, BoneTrack};
use crate::clip_source::{AnimationClipSource, ClipSamplingContext, ClipSamplingScratch};

const EXTRAPOLATIONS: [CurveExtrapolation; 5] = [
    CurveExtrapolation::Clamp,
    CurveExtrapolation::Loop,
    CurveExtrapolation::PingPong,
    CurveExtrapolation::LoopWithOffset,
    CurveExtrapolation::Linear,
];

const FRAME: f32 = 1.0 / 60.0;

/// Loads the clip its one byte numbers, so a test plays curves no clip file can hold.
struct BuiltClips(Vec<AnimationClip3D>);

impl AssetLoader for BuiltClips {
    type Asset = AnimationClip3D;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<AnimationClip3D, AssetError> {
        Ok(self.0[usize::from(bytes[0])].clone())
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// A server holding `clips`, and the id of each.
fn serve(clips: Vec<AnimationClip3D>) -> (AssetServer, Vec<AssetId>) {
    let ids: Vec<_> = clips.iter().map(|_| AssetId::new()).collect();
    let mut server = AssetServer::new();
    server.register_loader(BuiltClips(clips));
    for (index, &id) in ids.iter().enumerate() {
        let handle = server.load_from_bytes::<AnimationClip3D>(id, &[index as u8]);
        assert!(handle.get().is_some());
    }
    (server, ids)
}

fn skeleton(bones: u16) -> Arc<Skeleton3D> {
    Arc::new(Skeleton3D::new(
        (0..bones).map(|bone| format!("bone_{bone}")).collect(),
        (0..bones).map(|bone| bone as i16 - 1).collect(),
        vec![BoneTransform::IDENTITY; usize::from(bones)],
        vec![Matrix4x4::IDENTITY.to_glam(); usize::from(bones)],
    ))
}

fn evenly(count: u16) -> Vec<f32> {
    (0..count).map(|key| f32::from(key) / 30.0).collect()
}

/// A bone track with keys at `times`, its values set apart by `seed`.
fn track(
    bone_index: u16,
    times: &[f32],
    interpolation: CurveInterpolation,
    [pre, post]: [CurveExtrapolation; 2],
    seed: f32,
) -> BoneTrack {
    fn curve<T: acacia_curve::CurveValue>(
        times: &[f32],
        value: impl Fn(f32) -> T,
        interpolation: CurveInterpolation,
        [pre, post]: [CurveExtrapolation; 2],
    ) -> Curve<T> {
        let keys = times.iter().enumerate().map(|(index, &time)| {
            let at = index as f32;
            CurveKey::hermite(time, value(at), value(at + 0.5), value(at + 0.75))
        });
        curve_from_unchecked_keys(keys.collect(), interpolation)
            .with_pre_extrapolation(pre)
            .with_post_extrapolation(post)
    }
    let wave = move |at: f32| Vector3::new((at * 0.7 + seed).sin(), (at * 1.3).cos() * seed, at * 0.1);
    let ends = [pre, post];
    BoneTrack {
        bone_index,
        translations: curve(times, wave, interpolation, ends),
        rotations: curve(
            times,
            |at| {
                Quaternion::create_from_axis_angle(Vector3::UNIT_Y, at * 0.4 + seed)
                    * Quaternion::create_from_axis_angle(Vector3::UNIT_X, at * 0.2)
            },
            interpolation,
            ends,
        ),
        scales: curve(times, |at| Vector3::ONE + wave(at) * 0.25, interpolation, ends),
    }
}

/// A two-second looping clip whose bones cover each interpolation over dense keys, keys that
/// share a time, two keys, one key and none, most ending inside the clip so that the
/// extrapolations are read.
fn varied(ends: [CurveExtrapolation; 2], seed: f32) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(AssetId::NIL, 2.0, 30.0);
    clip.loop_mode = LoopMode::Loop;
    let bones = &mut clip.tracks.resident_mut().unwrap().bones;
    let sparse: Vec<_> = (0..8).map(|key| 0.3 + key as f32 * 0.2).collect();
    for interpolation in [
        CurveInterpolation::Step,
        CurveInterpolation::Linear,
        CurveInterpolation::CubicSpline,
        CurveInterpolation::CubicHermite,
    ] {
        for times in [
            &evenly(61)[..],
            &sparse,
            &[0.2, 0.8, 0.8, 0.8, 1.1, 1.5, 1.5],
            &[0.4, 1.6],
            &[0.7],
            &[],
        ] {
            bones.push(track(bones.len() as u16, times, interpolation, ends, seed));
        }
    }
    clip
}

const VARIED_BONES: u16 = 24;

fn bits(pose: &PoseBuffer) -> Vec<[u32; 10]> {
    let bits = |bone: &BoneTransform| {
        let (t, r, s) = (bone.translation, bone.rotation, bone.scale);
        [t.x, t.y, t.z, r.x, r.y, r.z, r.w, s.x, s.y, s.z].map(f32::to_bits)
    };
    pose.transforms.iter().map(bits).collect()
}

/// One character: the scratch its evaluations keep between frames.
struct Character {
    skeleton: Arc<Skeleton3D>,
    scratch: ClipSamplingScratch,
}

impl Character {
    fn new(skeleton: &Arc<Skeleton3D>) -> Self {
        Self {
            skeleton: Arc::clone(skeleton),
            scratch: ClipSamplingScratch::default(),
        }
    }

    /// One evaluation reading each sampler's clip at its cursor into `pose`, which `judge`
    /// sees after each.
    fn frame(
        &mut self,
        server: &AssetServer,
        reads: &[(ClipSampler, AssetId, f32)],
        pose: &mut PoseBuffer,
        mut judge: impl FnMut(AssetId, f32, &PoseBuffer),
    ) {
        let scratch = std::mem::take(&mut self.scratch);
        let context = ClipSamplingContext::new(AssetId::NIL, scratch).with_skeleton(Arc::clone(&self.skeleton));
        for &(sampler, clip, cursor) in reads {
            let source = AnimationClipSource::from(clip);
            let sampled = context.sample(sampler, source, Some(server), &self.skeleton, cursor, cursor, pose);
            assert!(sampled.is_some());
            judge(clip, cursor, pose);
        }
        self.scratch = context.into_scratch();
    }
}

/// Cursors of a clip played forwards past its end, backwards past its start, sought to and
/// fro, sped up and slowed down, stepped along its keys and stood outside its range.
fn cursors() -> Vec<f32> {
    let mut cursor = 0.0;
    let mut cursors = Vec::new();
    for (frames, step) in [(150, FRAME), (170, -FRAME), (40, 3.7 * FRAME), (40, 0.21 * FRAME)] {
        for _ in 0..frames {
            cursors.push(cursor);
            cursor += step;
        }
    }
    for sought in [1.9, 0.1, 1.2, 0.8, 1.5, 0.4, -0.3, 7.7, 0.0, 2.0, 4.0] {
        cursors.extend([sought, sought + FRAME, sought]);
    }
    cursors.extend((0..70).map(|key| key as f32 / 30.0));
    cursors.extend((0..70).rev().map(|key| key as f32 / 30.0));
    cursors
}

#[test]
fn every_remembered_pose_has_the_bits_of_a_fresh_one() {
    let skeleton = skeleton(VARIED_BONES);
    for pre in EXTRAPOLATIONS {
        for post in EXTRAPOLATIONS {
            let (server, ids) = serve(vec![varied([pre, post], 0.3), varied([post, pre], 1.7)]);
            let handle = server.get_handle::<AnimationClip3D>(ids[0]).unwrap();
            let mut characters = [Character::new(&skeleton), Character::new(&skeleton)];
            let mut pose = PoseBuffer::from_rest_pose(&skeleton);
            let mut fresh = PoseBuffer::from_rest_pose(&skeleton);
            for (frame, cursor) in cursors().into_iter().enumerate() {
                if frame == 60 {
                    // A hot reload with fewer bones and keys than the segments remember.
                    let mut reloaded = varied([pre, post], 2.9);
                    let bones = &mut reloaded.tracks.resident_mut().unwrap().bones;
                    bones.truncate(13);
                    bones[1] = track(1, &evenly(9), CurveInterpolation::Linear, [pre, post], 0.9);
                    assert!(acacia_loader::engine::handle_reload_with(&handle, reloaded));
                } else if frame == 200 {
                    let reloaded = varied([post, pre], 0.1);
                    assert!(acacia_loader::engine::handle_reload_with(&handle, reloaded));
                }
                // The first two samplers blend two clips, and swap them halfway.
                let (first, second) = if frame < 100 { (0, 1) } else { (1, 0) };
                for (lead, character) in [0.0, 0.77].into_iter().zip(&mut characters) {
                    let reads = [
                        (ClipSampler::Cursor(0), ids[first], cursor + lead),
                        (ClipSampler::Cursor(4), ids[second], 1.0 - cursor),
                        (ClipSampler::Montage(PlaybackHandle::INVALID), ids[first], cursor * 0.5),
                    ];
                    character.frame(&server, &reads, &mut pose, |id, cursor, pose| {
                        let clip = server.get_handle::<AnimationClip3D>(id).unwrap().get().unwrap();
                        fresh.transforms.clone_from(&skeleton.rest_pose);
                        clip.sample(cursor, &skeleton, &mut fresh).unwrap();
                        assert_eq!(bits(pose), bits(&fresh), "{pre:?} {post:?} frame {frame} at {cursor}");
                    });
                }
            }
        }
    }
}

/// Keys that count the searches their curve makes.
struct Counted<T> {
    keys: Vec<CurveKey<T>>,
    searches: Arc<AtomicUsize>,
}

impl<T: CurveValue + Copy + Send + Sync + 'static> CurveBacking<T> for Counted<T> {
    fn len(&self) -> usize {
        self.keys.len()
    }

    fn time(&self, index: usize) -> f32 {
        self.keys[index].time
    }

    fn value(&self, index: usize) -> T {
        self.keys[index].value
    }

    fn search_time(&self, time: f32) -> Result<usize, usize> {
        self.searches.fetch_add(1, Ordering::Relaxed);
        self.keys.binary_search_by(|key| key.time.total_cmp(&time))
    }

    fn count_at_or_before(&self, time: f32) -> usize {
        self.searches.fetch_add(1, Ordering::Relaxed);
        self.keys.partition_point(|key| key.time.total_cmp(&time).is_le())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

const COUNTED_BONES: u16 = 5;
const COUNTED_CURVES: usize = 3 * COUNTED_BONES as usize;

/// A two-second looping clip keyed on each frame, and the searches its curves have made.
fn counted() -> (AnimationClip3D, Arc<AtomicUsize>) {
    fn count<T: CurveValue + Copy + Send + Sync + 'static>(curve: &Curve<T>, searches: &Arc<AtomicUsize>) -> Curve<T> {
        let backing = Counted {
            keys: curve.keys().collect(),
            searches: Arc::clone(searches),
        };
        curve_from_compressed(Arc::new(backing), curve.interpolation())
    }
    let searches = Arc::new(AtomicUsize::new(0));
    let mut clip = AnimationClip3D::new(AssetId::NIL, 2.0, 30.0);
    clip.loop_mode = LoopMode::Loop;
    for bone in 0..COUNTED_BONES {
        let keyed = track(
            bone,
            &evenly(61),
            CurveInterpolation::Linear,
            [CurveExtrapolation::Clamp; 2],
            f32::from(bone),
        );
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: bone,
            translations: count(&keyed.translations, &searches),
            rotations: count(&keyed.rotations, &searches),
            scales: count(&keyed.scales, &searches),
        });
    }
    (clip, searches)
}

#[test]
fn a_playing_clip_searches_each_curve_only_where_playback_jumps() {
    let (clip, searches) = counted();
    let (server, ids) = serve(vec![clip]);
    let skeleton = skeleton(COUNTED_BONES);
    let mut character = Character::new(&skeleton);
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);
    let mut play = |from: f32, step: f32, frames: u16| {
        let before = searches.load(Ordering::Relaxed);
        for frame in 0..frames {
            let cursor = from + f32::from(frame) * step;
            // Two samplers of one clip, half a second apart.
            let reads = [
                (ClipSampler::Cursor(0), ids[0], cursor),
                (ClipSampler::Cursor(4), ids[0], cursor + 0.5),
            ];
            character.frame(&server, &reads, &mut pose, |_, _, _| {});
        }
        searches.load(Ordering::Relaxed) - before
    };
    let both = 2 * COUNTED_CURVES;
    assert_eq!(
        play(0.31, FRAME, 60),
        both,
        "one search a curve where each sampler starts"
    );
    assert_eq!(play(1.31, -FRAME, 60), 0, "playback turned around where it stood");
    assert_eq!(play(1.31, 0.3 * FRAME, 60), both, "a seek and slower playback");
}

#[test]
fn steady_playback_allocates_nothing_and_stopped_samplers_are_forgotten() {
    let (server, ids) = serve(vec![varied([CurveExtrapolation::Loop; 2], 0.3), counted().0]);
    let skeleton = skeleton(VARIED_BONES);
    let mut character = Character::new(&skeleton);
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);
    let mut frame = |frame: u16, samplers: std::ops::Range<u32>| {
        let cursor = f32::from(frame) * FRAME;
        let reads: Vec<_> = samplers
            .map(|sampler| (ClipSampler::Cursor(sampler * 4), ids[sampler as usize % 2], cursor))
            .collect();
        let ((), allocations) = allocations_during(|| character.frame(&server, &reads, &mut pose, |_, _, _| {}));
        let held = &character.scratch.held.poses;
        let segments = held.iter().map(|held| held.segments.len()).sum::<usize>();
        (allocations, held.len(), segments)
    };
    let bones = 2 * usize::from(VARIED_BONES);
    for at in 0..4 {
        frame(at, 0..2);
    }
    for at in 4..200 {
        assert_eq!(frame(at, 0..2), (0, 2, bones), "frame {at}");
    }
    // Each frame plays two samplers no frame before it did.
    for at in 0..50 {
        let (_, held, segments) = frame(at, u32::from(at) * 2..u32::from(at) * 2 + 2);
        assert_eq!((held, segments), (2, bones), "frame {at}");
    }
    assert!(character.scratch.segments.len() <= usize::from(VARIED_BONES));
}
