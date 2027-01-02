//! The `SpriteAnimator` calls of declared-access scripts, which name `SpriteAnimator`
//! in `call_read` or `call_write` as a game names it, through the `script`
//! module: each call reaches what the call type claims, and a play from a
//! script that declared `SpriteAnimator` for reading, or a read from one that left
//! it out, faults the frame.

use acacia_core::playback::{PlaybackHandle, PlaybackResult};
use acacia_core::{AssetId, AssetRef};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use super::super::forward_animation;
use super::{animated, bound, serve};
use crate::script::{SpriteAnimationClip, SpriteAnimator, SpritePlayError, SpriteReplacement};

/// The frame and progress a script reads.
type FrameRead = (Option<usize>, Option<f32>);

/// Plays `clip`, seeks it and reads the frame back, then plays it owned,
/// declaring `SpriteAnimator` writable. `clip` is not a `#[field]`, so a test
/// sets it once the script is attached.
#[script(access(call_write(SpriteAnimator)))]
#[derive(Clone, Default)]
struct ClipPlayer {
    clip: AssetRef<SpriteAnimationClip>,
    played: Option<(
        Result<FrameRead, SpritePlayError>,
        Result<PlaybackHandle, SpritePlayError>,
    )>,
}

impl Update for ClipPlayer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        let direct = SpriteAnimator::play(cx, node, self.clip).map(|()| {
            if let Some(animator) = SpriteAnimator::of(cx, node) {
                animator.seek(0.5).unwrap();
            }
            (
                SpriteAnimator::current_frame(cx, node),
                SpriteAnimator::progress(cx, node),
            )
        });
        let owner = acacia_core::engine::playback_owner_from_raw(7);
        let owned = SpriteAnimator::play_owned(cx, node, self.clip, SpriteReplacement::Interrupt, 2.0, owner);
        self.played = Some((direct, owned));
    }
}

/// Reads the frame and progress, declaring `SpriteAnimator` for reading.
#[script(access(call_read(SpriteAnimator)))]
#[derive(Clone, Default)]
struct FrameReader {
    read: Option<FrameRead>,
}

impl Update for FrameReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.read = Some((
            SpriteAnimator::current_frame(cx, node),
            SpriteAnimator::progress(cx, node),
        ));
    }
}

/// Plays `clip`, declaring `SpriteAnimator` for reading alone; a test sets
/// `clip` once the script is attached.
#[script(access(call_read(SpriteAnimator)))]
#[derive(Clone, Default)]
struct ReadOnlyPlayer {
    clip: AssetRef<SpriteAnimationClip>,
}

impl Update for ReadOnlyPlayer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        let _ = SpriteAnimator::play(cx, node, self.clip);
    }
}

/// Reads the frame, naming the node's children but not the `SpriteAnimator`
/// calls.
#[script(access(read(Children)))]
#[derive(Clone, Default)]
struct UndeclaredFrameReader;

impl Update for UndeclaredFrameReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        let _ = SpriteAnimator::current_frame(cx, node);
    }
}

#[test]
fn a_script_declaring_the_animator_writable_plays_a_clip_and_reads_it_back() {
    let mut harness = ScriptHarness::new();
    let id = AssetId::new();
    serve(&mut harness, &[(id, forward_animation(4, 0.25, 0))]);
    let node = animated(&mut harness);
    let clip = AssetRef::new(id);
    harness.attach(node, ClipPlayer::default());
    harness.script::<ClipPlayer, _>(node, |player, _| player.clip = clip);

    harness.update();

    let played = harness.script::<ClipPlayer, _>(node, |player, _| player.played);
    let (direct, owned) = played.expect("the script ran");
    let owned = owned.expect("the owned play starts");
    let result = harness.ctx(node, |ctx| {
        ctx.get_on::<SpriteAnimator>(node)
            .map(|animator| animator.query_playback(owned).result)
    });
    assert_eq!(direct, Ok((Some(2), Some(0.5))));
    assert_eq!(result, Some(PlaybackResult::Active));
    assert_eq!(bound(&mut harness, node), (id, true, owned, 2.0));
}

#[test]
fn a_script_declaring_the_animator_for_reading_reads_the_frame() {
    let mut harness = ScriptHarness::new();
    let id = AssetId::new();
    serve(&mut harness, &[(id, forward_animation(4, 0.25, 0))]);
    let node = animated(&mut harness);
    harness.ctx(node, |ctx| {
        SpriteAnimator::play(ctx, node, AssetRef::new(id)).expect("the clip is served");
        SpriteAnimator::of(ctx, node)
            .expect("the node has an animator")
            .seek(0.5)
            .unwrap();
    });
    harness.attach(node, FrameReader::default());

    harness.update();

    let read = harness.script::<FrameReader, _>(node, |reader, _| reader.read);
    assert_eq!(read, Some((Some(2), Some(0.5))));
}

#[test]
#[should_panic(expected = "`acacia_animation2d::ReadOnlyPlayer::update` faulted in Update on ")]
fn a_play_from_a_script_declaring_the_animator_for_reading_faults() {
    let mut harness = ScriptHarness::new();
    let id = AssetId::new();
    serve(&mut harness, &[(id, forward_animation(4, 0.25, 0))]);
    let node = animated(&mut harness);
    harness.attach(node, ReadOnlyPlayer::default());
    harness.script::<ReadOnlyPlayer, _>(node, |player, _| player.clip = AssetRef::new(id));
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_animation2d::UndeclaredFrameReader::update` faulted in Update on ")]
fn a_frame_read_from_a_script_not_declaring_the_animator_calls_faults() {
    let mut harness = ScriptHarness::new();
    serve(&mut harness, &[]);
    let node = animated(&mut harness);
    harness.attach(node, UndeclaredFrameReader);
    harness.update();
}
