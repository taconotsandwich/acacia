use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_mixer::state::options::PlayOptions;

fn captured_queue(commands: usize) -> AudioCommandCaptureLog {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    for _ in 0..commands {
        run.audio.set_paused(false).unwrap();
    }
    run.render(32);
    capture.stop();
    capture.snapshot()
}

#[test]
fn replay_admits_command_queue_storage_before_retaining_the_log() {
    let empty = captured_queue(0);
    let populated = captured_queue(32);
    assert_eq!(populated.commands.len(), 32);
    let memory = AudioMemory::default();
    let replay = AudioCommandReplay::new(empty, &memory).unwrap();
    let baseline = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    drop(replay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut replay = AudioCommandReplay::new(populated.clone(), &memory).unwrap();
    let populated_bytes = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    let preparation_peak = memory.usage(Some(AudioMemoryCategory::Dsp)).peak_bytes;
    assert!(
        populated_bytes > baseline,
        "retained commands consume the replay budget"
    );
    replay.render(&mut [0.0; 64]).unwrap();
    assert!(replay.is_finished());
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        populated_bytes,
        "draining commands retains the queue allocation until replay is dropped"
    );
    drop(replay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), baseline)
        .unwrap();
    assert!(matches!(
        AudioCommandReplay::new(populated.clone(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), preparation_peak)
        .unwrap();
    let replay = AudioCommandReplay::new(populated.clone(), &memory).unwrap();
    drop(replay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_charges_spare_render_block_capacity_and_releases_it_with_the_owner() {
    let mut log = captured_queue(0);
    let memory = AudioMemory::default();
    let replay = AudioCommandReplay::new(log.clone(), &memory).unwrap();
    let baseline = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    drop(replay);
    log.render_blocks.reserve(4096);
    let capacity = log.render_blocks.capacity();
    let spare_bytes = (capacity - log.render_blocks.len())
        * size_of::<acacia_audio_mixer::command_capture::AudioRecordedRenderBlock>();
    let mut replay = AudioCommandReplay::new(log, &memory).unwrap();
    let expected = baseline + spare_bytes as u64;
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        expected
    );
    replay.render(&mut [0.0; 64]).unwrap();
    assert!(replay.is_finished());
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        expected
    );
    drop(replay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_retains_nested_pcm_recipes_under_the_recording_budget_until_dispatch() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = AudioClip::buffered(
        vec![0.125; 16_384].into(),
        48_000,
        1,
        16_384,
        16_384.0 / 48_000.0,
    );
    run.audio.play(&source, &PlayOptions::default()).unwrap();
    run.render(32);
    capture.stop();
    let log = capture.snapshot();
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), 0)
        .unwrap();
    assert!(matches!(
        AudioCommandReplay::new(log.clone(), &memory),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Recording),
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), u64::MAX)
        .unwrap();
    let mut replay = AudioCommandReplay::new(log, &memory).unwrap();
    let retained = memory
        .usage(Some(AudioMemoryCategory::Recording))
        .reserved_bytes;
    assert!(retained > source.sample_bytes());
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), retained)
        .unwrap();
    let mut output = [0.0; 64];
    assert_eq!(replay.render(&mut output).unwrap(), 32);
    assert_eq!(output.as_slice(), run.samples);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes,
        0
    );
    assert_eq!(memory.samples().pcm_bytes, source.sample_bytes());
    drop(replay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
