use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use std::{ops::Deref, path::Path};

use super::*;
use crate::decode::ColorRange;

const LONG_GOP: &[u8] = include_bytes!("../../decode/fixtures/long_gop.webm");
const FULL_RANGE: &[u8] = include_bytes!("../../decode/fixtures/full_range.webm");
const SOURCE_SWAPS: usize = 64;
const FILE_RELOADS: usize = 16;
const REPLACEMENT_DECODER_LIMIT: u32 = 2;

struct StressFixture(std::path::PathBuf);

impl StressFixture {
    fn new(tag: &str) -> Self {
        Self(write_temp_video(tag))
    }
}

impl Deref for StressFixture {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for StressFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn wait_for_decoder_count(budget: &crate::decode::budget::DecodeBudget, expected: u32) {
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    loop {
        let observed = budget.live_decoders();
        if observed == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "decoder workers did not quiesce: expected={expected} observed={observed} timeout_ms={}",
            timeout.as_millis()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn rapid_source_replacement_64_times_discards_in_flight_frames() {
    let first = StressFixture::new("rapid-source-a");
    let second = StressFixture::new("rapid-source-b");
    std::fs::write(&*first, LONG_GOP).expect("write long-GOP source");
    std::fs::write(&*second, FULL_RANGE).expect("write full-range source");
    let first_src = first.to_string_lossy().into_owned();
    let second_src = second.to_string_lossy().into_owned();
    let markup = format!("<Video id=\"stress\" src=\"{first_src}\" autoplay=\"true\"/>");
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .and_then(|session| session.presented())
            .is_some()
    });
    let id = world
        .resource::<VideoState>()
        .sessions
        .keys()
        .next()
        .expect("video surface")
        .clone();
    let decode_budget = world.resource::<VideoState>().budget();
    let mut max_live_decoders = decode_budget.live_decoders();

    for replacement in 0..SOURCE_SWAPS {
        let (current_clip, stale_frame) = {
            let state = world.resource_mut::<VideoState>();
            let session = state.sessions.get_mut(&id).expect("current player");
            let clip = session.clip().get().expect("current loaded clip");
            let stale_frame = session
                .presented()
                .expect("current source has a presented frame")
                .frame
                .clone();
            session.clear_stream_for_test();
            (clip, stale_frame)
        };
        wait_for_decoder_count(&decode_budget, 0);
        let stale_pts = stale_frame.pts;
        let stale_range = stale_frame.color.range;
        let (stream, decode_gate, old_decoder_dropped, stale_frame_returned) =
            crate::stream::tests::gated_stream_for_clip(current_clip, &decode_budget, stale_frame);
        let held_stale = stream
            .current()
            .expect("controlled stream holds stale frame");
        assert_eq!(held_stale.pts, stale_pts);
        assert_eq!(held_stale.color.range, stale_range);
        {
            let session = world
                .resource_mut::<VideoState>()
                .sessions
                .get_mut(&id)
                .expect("current player");
            session.set_stream_for_test(stream);
            session.seek((session.duration() - 0.01).max(0.0));
        }
        acacia_ui_mount::ui_extension_system(&mut world);
        decode_gate.wait_until_entered();
        assert!(
            !old_decoder_dropped.load(Ordering::Acquire),
            "controlled decoder left before source replacement"
        );

        let (expected_src, expected_range) = if replacement % 2 == 0 {
            (&second_src, ColorRange::Full)
        } else {
            (&first_src, ColorRange::Limited)
        };
        assert_ne!(
            stale_range, expected_range,
            "the two sources must make stale frames distinguishable"
        );
        set_video_src(&mut world, entity, expected_src);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            world.resource::<AssetServer>().process_dependencies();
            acacia_ui_mount::ui_extension_system(&mut world);
            max_live_decoders = max_live_decoders.max(decode_budget.live_decoders());
            let state = world.resource::<VideoState>();
            let ready = state.sessions.get(&id).is_some_and(|session| {
                if session.src() != expected_src {
                    return false;
                }
                session.presented().is_some_and(|presented| {
                    assert!(
                        presented.frame.pts <= 1e-9,
                        "old frame at {} appeared after source replacement",
                        presented.frame.pts
                    );
                    assert_eq!(
                        presented.frame.color.range, expected_range,
                        "frame from the previous source appeared after replacement"
                    );
                    true
                })
            });
            if ready && decode_budget.live_decoders() == 1 {
                assert!(
                    old_decoder_dropped.load(Ordering::Acquire),
                    "old in-flight decoder survived source replacement"
                );
                assert!(
                    stale_frame_returned.load(Ordering::Acquire),
                    "interrupted decoder did not return its configured stale frame"
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "replacement player did not settle"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    println!(
        "rapid_source_replacement swaps={SOURCE_SWAPS} in_flight_decodes={SOURCE_SWAPS} stale_frames=0 live_decoders_after=1 max_live_decoders={max_live_decoders} threshold={REPLACEMENT_DECODER_LIMIT}"
    );
    assert!(
        max_live_decoders <= REPLACEMENT_DECODER_LIMIT,
        "source replacement retained an old decoder"
    );
    set_video_src(&mut world, entity, "");
    acacia_ui_mount::ui_extension_system(&mut world);
    wait_for_decoder_count(&decode_budget, 0);
}

#[test]
fn playing_file_hot_reload_16_times_replaces_the_live_clip() {
    let video = StressFixture::new("playing-file-reload");
    let src = video.to_string_lossy().into_owned();
    let markup = format!("<Video id=\"reload\" src=\"{src}\" autoplay=\"true\"/>");
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .and_then(|session| session.presented())
            .is_some()
    });
    let (id, handle, initial_generation) = {
        let state = world.resource::<VideoState>();
        let (id, session) = state.sessions.iter().next().expect("playing file session");
        (
            id.clone(),
            session.clip().clone(),
            state
                .snapshot(id.token())
                .expect("initial snapshot")
                .generation,
        )
    };
    let decode_budget = world.resource::<VideoState>().budget();
    let mut previous_clip = handle.get().expect("initial loaded clip");
    let mut max_live_decoders = decode_budget.live_decoders();
    let mut stale_frame_observations = 0;

    for reload in 0..FILE_RELOADS {
        let (bytes, expected_range) = if reload % 2 == 0 {
            (FULL_RANGE, ColorRange::Full)
        } else {
            (WEBM, ColorRange::Limited)
        };
        std::fs::write(&*video, bytes).expect("replace playing source file");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            acacia_ui_mount::ui_extension_system(&mut world);
            max_live_decoders = max_live_decoders.max(decode_budget.live_decoders());
            let replacement = handle.get().expect("hot-reloaded clip");
            let replacement_visible = !Arc::ptr_eq(&previous_clip, &replacement);
            let state = world.resource::<VideoState>();
            let session = state
                .sessions
                .get(&id)
                .expect("playing file session survives");
            let presented_matches = session.presented().is_some_and(|presented| {
                presented.frame.color.range == expected_range && presented.frame.pts <= 1e-9
            });
            if replacement_visible && session.presented().is_some() && !presented_matches {
                stale_frame_observations += 1;
            }
            let ready = session.state() == PlaybackState::Playing
                && session
                    .stream()
                    .is_some_and(|stream| stream.matches_clip(&replacement))
                && presented_matches;
            if replacement_visible && ready && decode_budget.live_decoders() == 1 {
                previous_clip = replacement;
                break;
            }
            assert!(
                Instant::now() < deadline,
                "filesystem hot reload did not settle"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let generation = world
            .resource::<VideoState>()
            .snapshot(id.token())
            .expect("reloaded snapshot")
            .generation;
        assert_eq!(generation, initial_generation + reload as u32 + 1);
    }

    let final_generation = world
        .resource::<VideoState>()
        .snapshot(id.token())
        .expect("final snapshot")
        .generation;
    println!(
        "playing_file_hot_reload reloads={FILE_RELOADS} generation_delta={} stale_frame_observations={stale_frame_observations} threshold=0 live_decoders_after=1 max_live_decoders={max_live_decoders} threshold={REPLACEMENT_DECODER_LIMIT}",
        final_generation - initial_generation,
    );
    assert_eq!(
        stale_frame_observations, 0,
        "hot reload exposed a frame from the previous clip"
    );
    assert!(
        max_live_decoders <= REPLACEMENT_DECODER_LIMIT,
        "hot reload retained an old decoder"
    );
    set_video_src(&mut world, entity, "");
    acacia_ui_mount::ui_extension_system(&mut world);
    wait_for_decoder_count(&decode_budget, 0);
}
