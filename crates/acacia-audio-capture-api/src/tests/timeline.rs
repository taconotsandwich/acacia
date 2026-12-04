use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

fn block(render_block: u64, paused: bool) -> AudioRecordedRenderBlock {
    AudioRecordedRenderBlock {
        mixer: u64::MAX - render_block,
        render_block,
        render_frame: render_block * 256,
        dsp_sample: (1 << 40) + render_block,
        frames: 256,
        max_frames: 1024,
        sample_rate: u32::MAX - 1,
        channels: u16::MAX,
        paused,
    }
}

#[test]
fn a_new_timeline_is_active_and_empty() {
    let memory = AudioMemory::default();
    let timeline = Timeline::new(2, &memory).unwrap();
    assert!(timeline.active());
    assert!(!timeline.has_inflight());
    assert_eq!(timeline.snapshot(), (vec![], 0, 0));
}

#[test]
fn claimed_blocks_stay_pending_until_finished() {
    let memory = AudioMemory::default();
    let timeline = Timeline::new(2, &memory).unwrap();
    assert_eq!(timeline.claim(), Some(0));
    assert!(timeline.has_inflight());
    assert_eq!(timeline.snapshot(), (vec![], 1, 0));
    assert_eq!(timeline.claim(), Some(1));
    timeline.finish(1, block(1, true));
    assert!(timeline.has_inflight());
    assert_eq!(timeline.snapshot(), (vec![block(1, true)], 1, 0));
    timeline.finish(0, block(0, false));
    assert!(!timeline.has_inflight());
    assert_eq!(timeline.snapshot(), (vec![block(0, false), block(1, true)], 0, 0));
}

#[test]
fn blocks_past_capacity_are_counted_as_missed() {
    let memory = AudioMemory::default();
    let timeline = Timeline::new(1, &memory).unwrap();
    assert_eq!(timeline.claim(), Some(0));
    assert_eq!(timeline.claim(), Some(1));
    assert_eq!(timeline.claim(), Some(2));
    timeline.finish(0, block(0, true));
    timeline.finish(1, block(1, false));
    assert!(timeline.has_inflight());
    timeline.finish(2, block(2, false));
    assert!(!timeline.has_inflight());
    assert_eq!(timeline.snapshot(), (vec![block(0, true)], 0, 2));
}

#[test]
fn a_stopped_timeline_claims_nothing_and_keeps_its_blocks() {
    let memory = AudioMemory::default();
    let timeline = Timeline::new(2, &memory).unwrap();
    assert_eq!(timeline.claim(), Some(0));
    timeline.stop();
    assert!(!timeline.active());
    assert!(timeline.has_inflight());
    assert_eq!(timeline.claim(), None);
    timeline.finish(0, block(0, false));
    assert!(!timeline.has_inflight());
    assert_eq!(timeline.snapshot(), (vec![block(0, false)], 0, 0));
    timeline.stop();
    assert!(!timeline.active());
}

#[test]
fn slots_are_charged_to_recording_memory() {
    let memory = AudioMemory::default();
    let recording = || memory.usage(Some(AudioMemoryCategory::Recording)).reserved_bytes;
    let empty = Timeline::new(0, &memory).unwrap();
    let base = recording();
    let timeline = Timeline::new(8, &memory).unwrap();
    assert_eq!(recording() - base, base + 8 * size_of::<Slot>() as u64);
    drop((timeline, empty));
    assert_eq!(recording(), 0);
}
