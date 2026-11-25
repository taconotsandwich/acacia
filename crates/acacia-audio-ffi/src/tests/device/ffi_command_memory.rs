use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::config::AudioConfig;

fn complete_log() -> Vec<u8> {
    let config = AudioConfig {
        buffer_size: 32,
        physical_voices: 1,
        virtual_voices: 1,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(sender, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    mixer.clock = audio.clock_handle();
    let capture = audio.capture_commands(Default::default()).unwrap();
    mixer.apply_command(receiver.recv().unwrap()).unwrap();
    mixer.render(&mut [0.0; 64], 32, 2, 48_000);
    mixer.drain_reclaims();
    capture.stop();
    serde_json::to_vec(&capture.snapshot()).unwrap()
}

#[test]
fn imported_log_admission_precedes_copy_and_survives_handle_release() {
    let bytes = complete_log();
    let mut handle = 0;
    assert_eq!(
        crate::device::acacia_audio_memory_create(Out::from(&mut handle)),
        StatusCode::Ok
    );
    let memory = crate::device::memory::resolve(handle).unwrap();
    let mut log = 91;
    for category in [
        Some(AudioMemoryCategory::Recording),
        Some(AudioMemoryCategory::Dsp),
        None,
    ] {
        memory.set_limit(category, 0).unwrap();
        // SAFETY: `bytes` is readable for its length.
        let status = unsafe {
            acacia_audio_command_log_import(
                handle,
                bytes.as_ptr(),
                bytes.len() as u64,
                Out::from(&mut log),
            )
        };
        assert_eq!(status, StatusCode::PoolFull);
        assert_eq!(log, 91);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(category, u64::MAX).unwrap();
    }
    // SAFETY: the literal is readable for its 2 bytes.
    let status =
        unsafe { acacia_audio_command_log_import(handle, b"{}".as_ptr(), 2, Out::from(&mut log)) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(log, 91);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    // SAFETY: `bytes` is readable for its length.
    let status = unsafe {
        acacia_audio_command_log_import(
            handle,
            bytes.as_ptr(),
            bytes.len() as u64,
            Out::from(&mut log),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes,
        bytes.len() as u64
    );
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes > 0);
    let owner = get(&logs::LOGS, log).unwrap();
    assert_eq!(
        crate::device::acacia_audio_memory_release(handle),
        StatusCode::Ok
    );
    assert_eq!(read_log(log), bytes);
    assert_eq!(acacia_audio_command_log_release(log), StatusCode::Ok);
    assert_eq!(owner.as_slice(), bytes);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes,
        bytes.len() as u64
    );
    drop(owner);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn capture_handle_refusal_submits_nothing_and_snapshot_refusal_keeps_capture_alive() {
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(sender, &AudioConfig::default());
    let memory = audio.memory();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(audio);
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline).unwrap();
    let capture = enter_world(&mut world, |_| {
        let mut capture = 91;
        assert_eq!(
            acacia_audio_command_capture_start(Some(&options()), Out::from(&mut capture)),
            StatusCode::PoolFull
        );
        assert_eq!(capture, 91);
        assert!(receiver.is_empty());
        memory.set_limit(None, u64::MAX).unwrap();
        assert_eq!(
            acacia_audio_command_capture_start(Some(&options()), Out::from(&mut capture)),
            StatusCode::Ok
        );
        capture
    })
    .expect("no world is bound");
    let retained = memory.usage(None).reserved_bytes;
    let recording = memory
        .usage(Some(AudioMemoryCategory::Recording))
        .reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), recording)
        .unwrap();
    let mut log = 92;
    assert_eq!(
        acacia_audio_command_capture_snapshot(capture, Out::from(&mut log)),
        StatusCode::PoolFull
    );
    assert_eq!(log, 92);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert!(get(&CAPTURES, capture).unwrap().snapshot().status.recording);
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), u64::MAX)
        .unwrap();
    assert_eq!(
        acacia_audio_command_capture_snapshot(capture, Out::from(&mut log)),
        StatusCode::Ok
    );
    let exported = read_log(log);
    assert_eq!(
        acacia_audio_command_capture_release(capture),
        StatusCode::Ok
    );
    drop(world);
    drop(receiver);
    assert_eq!(read_log(log), exported);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes,
        exported.len() as u64
    );
    assert_eq!(acacia_audio_command_log_release(log), StatusCode::Ok);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn released_registry_entries_keep_their_budget_while_readers_own_the_value() {
    let registry: Registry<[u8; 64]> = OnceLock::new();
    let memory = AudioMemory::default();
    let storage = entry_storage::<[u8; 64]>(&memory).unwrap();
    let admitted = memory.usage(None).reserved_bytes;
    let handle = insert(&registry, [7; 64], storage);
    let reader = get(&registry, handle).unwrap();
    assert_eq!(release(&registry, handle), StatusCode::Ok);
    assert_eq!(memory.usage(None).reserved_bytes, admitted);
    assert_eq!(reader.value, [7; 64]);
    drop(reader);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
