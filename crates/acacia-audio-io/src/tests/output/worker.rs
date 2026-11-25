use super::*;
use acacia_audio_mixer::{AudioOutputMode, config::AudioConfig};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

#[path = "worker_web.rs"]
mod web;

#[test]
fn worker_refusal_keeps_manual_output_usable_and_retry_releases_its_context() {
    let control = crate::runtime_control::AudioRuntimeControl::new(Default::default());
    let config = AudioConfig {
        output_mode: AudioOutputMode::Manual,
        physical_voices: 2,
        virtual_voices: 4,
        buffer_size: 8,
        ..Default::default()
    };
    let (stream, _) = super::super::AudioOutputStream::open(
        &config,
        AudioDiagnostics::default(),
        control.clone(),
        None,
    )
    .unwrap();
    let memory = control.memory.clone();
    let before = memory.usage(None).reserved_bytes;
    memory.set_limit(None, before).unwrap();
    assert!(
        matches!(RenderWorker::start(stream.access.clone()), Err(error)
        if error.kind() == cpal::ErrorKind::BackendError)
    );
    assert_eq!(memory.usage(None).reserved_bytes, before);
    stream.access.render_into(&mut [0.0; 16]).unwrap();
    assert_eq!(stream.access.clock.current_samples(), 8);
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<control::WorkerControl>() as u64;
    memory.set_limit(None, before + bytes).unwrap();
    let worker = RenderWorker::start(stream.access.clone()).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, before + bytes);
    drop(worker);
    assert_eq!(memory.usage(None).reserved_bytes, before);
    stream.access.render_into(&mut [0.0; 16]).unwrap();
    assert_eq!(stream.access.clock.current_samples(), 16);
    drop(stream);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0 && retained < before);
    drop(control);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
