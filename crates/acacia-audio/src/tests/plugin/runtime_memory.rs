use super::*;
use crate::{AudioMemory, AudioMemoryCategory, AudioOutputMode};

fn config() -> AudioConfig {
    AudioConfig {
        output_mode: AudioOutputMode::Manual,
        physical_voices: 1,
        virtual_voices: 2,
        buffer_size: 64,
        max_stream_voices: 1,
        ..Default::default()
    }
}

fn close(process: &mut Option<ProcessRuntime>) {
    if let Some(runtime) = process.take() {
        let control = runtime.handles.runtime_control.clone();
        close_runtime(&control, runtime);
    }
}

#[test]
fn runtime_and_bank_work_share_the_state_memory_limit() {
    let config = config();
    let memory = AudioMemory::default();
    let mut process = None;
    let handles = prepare_process_runtime(&config, Some(memory.clone()), &mut process);
    assert!(process.is_some());
    let state = AudioState::from_runtime(
        handles.command_tx,
        handles.clock,
        handles.diagnostics,
        handles.reclaim_rx,
        handles.runtime_control.clone(),
        handles.generation,
        true,
        &handles.effective_config,
    );
    let category = Some(AudioMemoryCategory::Streams);
    let baseline = memory.usage(category).reserved_bytes;
    state.memory().set_limit(category, baseline + 64).unwrap();
    let reservation = handles
        .runtime_control
        .memory
        .reserve(AudioMemoryCategory::Streams, 64)
        .unwrap();
    assert_eq!(state.memory().usage(category).reserved_bytes, baseline + 64);
    assert!(matches!(
        handles
            .runtime_control
            .memory
            .reserve(AudioMemoryCategory::Streams, 1),
        Err(crate::AudioError::MemoryBudget { available: 0, .. })
    ));
    let clip = crate::AudioClip::buffered(Arc::from([0.25; 32]), 48_000, 1, 32, 0.0);
    state.banks().admit([&clip]).unwrap();
    assert_eq!(
        handles.runtime_control.memory.samples().resident_bytes(),
        128
    );
    drop(state);
    drop(clip);
    assert_eq!(memory.samples().resident_bytes(), 0);
    drop(reservation);
    assert_eq!(memory.usage(category).reserved_bytes, baseline);
    close(&mut process);
}

#[test]
fn restarting_the_process_generation_keeps_its_memory_owner_and_limits() {
    let config = config();
    let memory = AudioMemory::default();
    let mut process = None;
    let first = prepare_process_runtime(&config, Some(memory.clone()), &mut process);
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), 1234)
        .unwrap();
    let next = prepare_process_runtime(&config, None, &mut process);
    assert!(next.runtime_control.is_same_runtime(&first.runtime_control));
    assert!(next.runtime_control.memory.is_same(&memory));
    assert!(Arc::ptr_eq(&first.clock, &next.clock));
    assert_ne!(first.generation, next.generation);
    assert_eq!(
        next.runtime_control
            .memory
            .usage(Some(AudioMemoryCategory::Samples))
            .limit_bytes,
        1234
    );
    close(&mut process);
}

#[test]
fn promoting_another_owner_retires_the_previous_process_and_preserves_its_bank_budget() {
    let config = config();
    let mut process = None;
    let first = prepare_process_runtime(&config, None, &mut process);
    let old_access = Arc::downgrade(&first.runtime_control.output_access().unwrap());
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &config);
    let bank = state.banks().create("retained").unwrap();
    let retained = state.memory();
    retained
        .set_limit(Some(AudioMemoryCategory::Samples), 1234)
        .unwrap();
    let next = prepare_process_runtime(&config, Some(retained.clone()), &mut process);
    assert!(!next.runtime_control.is_same_runtime(&first.runtime_control));
    assert_ne!(first.runtime_control.current_generation(), first.generation);
    assert!(old_access.upgrade().is_none());
    state.replace_runtime(
        next.command_tx,
        next.clock,
        next.diagnostics,
        next.reclaim_rx,
        next.runtime_control.clone(),
        next.generation,
        true,
        &next.effective_config,
    );
    assert_eq!(state.banks().info(bank).unwrap().name, "retained");
    assert!(state.memory().is_same(&retained));
    assert!(next.runtime_control.memory.is_same(&retained));
    assert_eq!(
        state
            .memory()
            .usage(Some(AudioMemoryCategory::Samples))
            .limit_bytes,
        1234
    );
    close(&mut process);
}
