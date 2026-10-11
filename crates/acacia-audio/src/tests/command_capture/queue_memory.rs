use super::*;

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
    let spare_bytes =
        (capacity - log.render_blocks.len()) * size_of::<crate::AudioRecordedRenderBlock>();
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
