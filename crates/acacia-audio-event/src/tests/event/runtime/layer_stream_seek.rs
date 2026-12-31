use acacia_audio_clock::Quantization;
#[cfg(all(feature = "wav", not(target_arch = "wasm32")))]
use acacia_audio_core::AudioCodec;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_voice::{voice::stream::StreamingVoiceProducer, voice::stream::streaming_voice_with_latency};

use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioRenderState;

use super::layer_seek::{begin, layered, level};
use super::*;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_voice::voice::stream::StreamingVoiceConsumerInternal;

pub(super) fn delay_replacement(h: &mut Harness, id: AudioEventId, member: usize) -> StreamingVoiceProducer {
    let AudioCommand::TransitionGroup(mut group) = h.receiver.recv().unwrap() else {
        panic!("prepared transition");
    };
    let (producer, stream) = streaming_voice_with_latency(48_000, 1, 100).unwrap();
    let signal = stream.priming_signal();
    let gate = Arc::new(
        acacia_audio_voice::voice::group::GroupStart::new(
            vec![signal.clone()],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    if let Some(bridge) = group.bridge.as_mut().filter(|bridge| bridge.slot == member) {
        bridge.start = Arc::new(
            acacia_audio_voice::voice::group::GroupStart::new(vec![signal], &acacia_audio_core::AudioMemory::default())
                .unwrap(),
        );
    }
    group.voices[member].as_mut().unwrap().sample_source =
        acacia_audio_mixer::mixer::state::VoiceSampleSource::Stream(stream.claim());
    group.start = Arc::clone(&gate);
    group.progress = Arc::new(
        acacia_audio_mixer::event::transition_status::TransitionProgress::new(
            Arc::clone(&gate),
            group.at,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    h.events
        .instance_mut(id)
        .unwrap()
        .last_transition
        .as_mut()
        .unwrap()
        .progress = Some(Arc::clone(&group.progress));
    let request = h.events.instance_mut(id).unwrap().transition.as_mut().unwrap();
    request.start = Some(gate);
    request.progress = Some(Arc::clone(&group.progress));
    h.engine.apply_command(AudioCommand::TransitionGroup(group)).unwrap();
    producer
}

#[test]
fn seek_waits_for_every_decoder_and_rebases_markers_at_the_actual_start() {
    let mut h = Harness::new(16);
    h.clip("short", 4096);
    h.clip("long", 4096);
    let mut definition = layered();
    definition.effects = vec![AudioEffectConfig::Gain { gain_db: 0.0 }.into()];
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(48);
    h.tick();
    h.events.drain_notices().for_each(drop);
    h.events.set_timeline_position(id, 0.0).unwrap();
    h.tick();
    let mut producer = delay_replacement(&mut h, id, 1);
    let waiting = h.render(192);
    for value in waiting {
        level(value, 2.0);
    }
    h.tick();
    assert_eq!(h.events.timeline_position(id), 0.0);
    assert!(
        !h.events
            .drain_notices()
            .any(|notice| matches!(notice, PendingNotice::Marker(_)))
    );
    h.events.set_volume(id, 0.25).unwrap();
    h.events.set_effect_param(id, 0, 0, -6.0).unwrap();
    h.tick();
    assert!(h.render(48).iter().all(|value| *value > 0.0));
    producer.write_interleaved(&[0.5; 1200]);
    let output = h.render(192);
    level(output[191 * 2], 0.5 * 10.0_f32.powf(-6.0 / 20.0));
    h.tick();
    assert!((h.events.timeline_position(id) - 96.0 / 48_000.0).abs() < 1e-8);
    let markers: Vec<_> = h
        .events
        .drain_notices()
        .filter_map(|notice| match notice {
            PendingNotice::Marker(AudioMarkerNotice {
                index: marker,
                dsp_sample,
                ..
            }) => Some((marker, dsp_sample)),
            _ => None,
        })
        .collect();
    assert_eq!(markers, [(0, 384), (1, 432)]);
}

#[test]
fn a_scheduled_stop_cancels_unprimed_replacements_on_its_exact_sample() {
    for at in [72, 200] {
        let mut h = Harness::new(8);
        h.clip("short", 4096);
        h.clip("long", 4096);
        let id = begin(&mut h);
        h.render(48);
        h.events.set_timeline_position(id, 0.01).unwrap();
        h.tick();
        let mut producer = delay_replacement(&mut h, id, 1);
        let voice = h.events.instance(id).unwrap().voices[0].id;
        h.audio.stop_at(voice, (at).into(), AudioFade::IMMEDIATE).unwrap();
        let output = h.render(256);
        assert!(output[0] > 0.0);
        assert!(output[(at as usize - 48) * 2..].iter().all(|value| *value == 0.0));
        for voice in &h.events.instance(id).unwrap().voices {
            assert_eq!(voice.monitor.read().state, AudioRenderState::Stopped);
            assert_eq!(voice.monitor.read().dsp_sample, at);
        }
        producer.write_interleaved(&[0.5; 1200]);
        assert!(h.render(128).iter().all(|value| *value == 0.0));
        h.tick();
        assert_eq!(h.events.state(id), EventState::Stopped);
    }
}

#[test]
fn runtime_reset_cancels_pending_replacements_without_callback_destruction() {
    let mut h = Harness::new(8);
    h.clip("short", 4096);
    h.clip("long", 4096);
    let id = begin(&mut h);
    h.render(48);
    h.events.set_timeline_position(id, 0.01).unwrap();
    h.tick();
    let mut producer = delay_replacement(&mut h, id, 1);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.reset_runtime_generation();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    producer.write_interleaved(&[0.5; 1200]);
    assert!(h.render(256).iter().all(|value| *value == 0.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[cfg(all(feature = "wav", not(target_arch = "wasm32")))]
#[test]
fn encoded_stream_layers_reopen_together_at_the_stream_limit() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            physical_voices: 2,
            virtual_voices: 2,
            max_stream_voices: 2,
            ..Default::default()
        },
        8,
    );
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for frame in 0..48_000 {
        writer
            .write_sample(if frame < 4800 { 0.25_f32 } else { 0.5_f32 })
            .unwrap();
    }
    writer.finalize().unwrap();
    let bytes: Arc<[u8]> = bytes.into_inner().into();
    for path in ["short", "long"] {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            acacia_audio_core::engine::streaming_encoded_clip(
                path.into(),
                AudioCodec::Wav,
                Arc::clone(&bytes),
                48_000,
                1,
                48_000,
                1.0,
            ),
        );
        h.clips.insert(path.into(), handle);
    }
    let id = begin(&mut h);
    let wait_ready = |h: &Harness| {
        crate::workloads::wait::wait_until("stream worker failed to prime", None, || {
            (h.events
                .instance(id)
                .unwrap()
                .transition
                .as_ref()
                .and_then(|request| request.start.as_ref())
                .or(h.events.instance(id).unwrap().layer_start.as_ref())
                .unwrap()
                .primed())
            .then_some(())
        });
    };
    wait_ready(&h);
    level(h.render(32)[0], 1.0);
    h.tick();
    h.events.set_timeline_position(id, 0.125).unwrap();
    h.tick();
    assert!(h.events.instance(id).unwrap().error().is_none());
    assert_eq!(h.receiver.len(), 1);
    wait_ready(&h);
    let output = h.render(256);
    level(output[191 * 2], 2.0);
    h.tick();
    for voice in &h.events.instance(id).unwrap().voices {
        assert!((voice.monitor.position_seconds() - (6000.0 + 160.0) / 48_000.0).abs() < 1e-8);
    }
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
}
