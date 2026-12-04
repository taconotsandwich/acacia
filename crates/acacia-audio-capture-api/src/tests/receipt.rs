use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

const AT: AudioCommandApplication = AudioCommandApplication {
    mixer: 3,
    order: 4,
    render_block: 5,
    render_frame: 6,
    dsp_sample: 7,
};

fn timeline(capacity: usize, memory: &AudioMemory) -> Arc<Timeline> {
    Arc::new(Timeline::new(capacity, memory).unwrap())
}

#[test]
fn receipts_settle_once_as_dispatched_rejected_or_discarded() {
    let memory = AudioMemory::default();
    let dispatched = Receipt::new(&memory).unwrap();
    assert_eq!(dispatched.read(), (AudioCommandDisposition::Queued, None));
    dispatched.applied(AT, false);
    assert_eq!(dispatched.read(), (AudioCommandDisposition::Dispatched, Some(AT)));
    dispatched.discarded();
    assert_eq!(dispatched.read(), (AudioCommandDisposition::Dispatched, Some(AT)));

    let rejected = Receipt::new(&memory).unwrap();
    rejected.applied(AT, true);
    assert_eq!(rejected.read(), (AudioCommandDisposition::Rejected, Some(AT)));

    let discarded = Receipt::new(&memory).unwrap();
    discarded.discarded();
    assert_eq!(discarded.read(), (AudioCommandDisposition::Discarded, None));
}

#[test]
fn dropping_an_envelope_discards_only_an_unsettled_receipt() {
    let memory = AudioMemory::default();
    let envelope = |receipt: &Arc<Receipt>| CapturedCommand::<u32, ()> {
        checkpoint: None,
        command: Some(5),
        receipt: Arc::clone(receipt),
        timeline: timeline(1, &memory),
        storage: memory.reserve(AudioMemoryCategory::Recording, 0).unwrap(),
    };
    let unsettled = Arc::new(Receipt::new(&memory).unwrap());
    drop(envelope(&unsettled));
    assert_eq!(unsettled.read(), (AudioCommandDisposition::Discarded, None));

    let applied = Arc::new(Receipt::new(&memory).unwrap());
    let command = envelope(&applied);
    applied.applied(AT, false);
    drop(command);
    assert_eq!(applied.read(), (AudioCommandDisposition::Dispatched, Some(AT)));
}

#[test]
fn render_position_counts_blocks_frames_and_commands() {
    let mut position = RenderPosition::default();
    let mixer = position.current(0).mixer;
    assert_ne!(RenderPosition::default().current(0).mixer, mixer);
    assert!(position.begin_render(0, 2, 48_000, 10, false, 256).is_none());
    assert_eq!(position.frame(), 0);
    assert!(position.begin_render(128, 2, 48_000, 10, false, 256).is_none());
    assert!(position.begin_render(64, 2, 48_000, 138, false, 256).is_none());
    assert_eq!(position.frame(), 192);
    assert_eq!(
        position.current(500),
        AudioCommandApplication {
            mixer,
            order: 0,
            render_block: 2,
            render_frame: 192,
            dsp_sample: 500,
        }
    );
    position.dispatched();
    position.dispatched();
    assert_eq!(position.current(9).order, 2);
    assert_eq!(
        position.command(9),
        AudioCommandApplication {
            mixer,
            order: 1,
            render_block: 2,
            render_frame: 192,
            dsp_sample: 9,
        }
    );
    position.restore(AT);
    assert_eq!(position.current(AT.dsp_sample), AT);
    assert_eq!(position.frame(), AT.render_frame);
}

#[test]
fn an_attached_timeline_records_each_rendered_block() {
    let memory = AudioMemory::default();
    let timeline = timeline(4, &memory);
    let mut position = RenderPosition::default();
    let mixer = position.current(0).mixer;
    assert!(position.begin_render(32, 2, 48_000, 0, false, 256).is_none());
    assert!(position.attach(&timeline).is_none());
    assert!(position.begin_render(0, 2, 48_000, 32, false, 256).is_none());
    assert!(!timeline.has_inflight());
    let ticket = position.begin_render(64, 6, 44_100, 32, true, 512);
    let block = AudioRecordedRenderBlock {
        mixer,
        render_block: 1,
        render_frame: 32,
        dsp_sample: 32,
        frames: 64,
        max_frames: 512,
        sample_rate: 44_100,
        channels: 6,
        paused: true,
    };
    assert_eq!(ticket, Some((0, block)));
    assert!(timeline.has_inflight());
    position.finish_render(ticket);
    position.finish_render(None);
    assert!(!timeline.has_inflight());
    assert_eq!(timeline.snapshot(), (vec![block], 0, 0));
    assert_eq!(position.frame(), 96);
}

#[test]
fn attach_switches_only_to_another_active_timeline() {
    let memory = AudioMemory::default();
    let first = timeline(1, &memory);
    let second = timeline(1, &memory);
    let mut position = RenderPosition::default();
    assert!(!position.stopped());
    assert!(position.retire().is_none());
    assert!(position.attach(&first).is_none());
    assert!(position.attach(&first).is_none());
    assert!(Arc::ptr_eq(&position.attach(&second).unwrap(), &first));
    first.stop();
    assert!(!position.stopped());
    assert!(position.retire().is_none());
    second.stop();
    assert!(position.attach(&first).is_none());
    assert!(position.stopped());
    assert!(Arc::ptr_eq(&position.retire().unwrap(), &second));
    assert!(!position.stopped());
    assert!(position.retire().is_none());
}
