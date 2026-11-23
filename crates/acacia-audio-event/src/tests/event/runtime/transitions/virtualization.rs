use super::*;
use acacia_audio_device::AudioNotice;
use acacia_audio_device::EventLayer;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::transition_status::TransitionPhase;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::monitor::PlaybackState;
use acacia_audio_mixer::voice::oscillator::OscillatorOptions;
use acacia_audio_mixer::voice::source::VoiceState;

#[test]
fn capacity_eviction_of_a_pending_destination_cancels_it_and_retires_its_old_source() {
    let mut h = Harness::with_config(
        AudioConfig {
            physical_voices: 1,
            virtual_voices: 1,
            ..Default::default()
        },
        16,
    );
    let mut data = with_transition(false);
    data.timeline.transitions[0].fade = Fade::NONE;
    let id = begin(&mut h, data);
    let original = h.events.instance(id).unwrap().voices[0].monitor.clone();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    let replacement = h.events.instance(id).unwrap().voices[0].monitor.clone();
    let incoming = h
        .audio
        .play_oscillator(
            OscillatorOptions::default(),
            &PlayOptions {
                priority: 255,
                ..Default::default()
            },
        )
        .unwrap();
    let mut output = [0.0; 2];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        while let Ok(command) = h.receiver.try_recv() {
            h.engine.apply_command(command).unwrap();
        }
        h.engine.render(&mut output, 1, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    h.engine.advance_clock(1);
    h.engine.drain_reclaims();
    h.tick();
    assert_eq!(replacement.read().state, PlaybackState::Evicted);
    assert_eq!(original.read().state, PlaybackState::Stopped);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(
        h.events.transition_status(id).unwrap().unwrap().phase,
        TransitionPhase::Cancelled
    );
    assert_eq!(h.audio.voice_state(incoming), VoiceState::Playing);
    assert_eq!(h.engine.active_voices.len(), 1);
}

#[test]
fn virtual_crossfades_and_bridges_keep_timeline_markers_and_promote_at_the_live_position() {
    for layered in [false, true] {
        for bridge in [false, true] {
            let mut h = Harness::with_config(
                AudioConfig {
                    physical_voices: 1,
                    virtual_voices: 8,
                    ..Default::default()
                },
                32,
            );
            let mut data = with_transition(layered);
            let transition = &mut data.timeline.transitions[0];
            transition.quantization = Quantization::NextTick;
            if bridge {
                h.clip("bridge", 1000);
                transition.instrument = Some(EventLayer {
                    clip: "bridge".into(),
                    volume: 0.25,
                    playback_rate: 1.0,
                    ..Default::default()
                });
                transition.bridge_seconds = Some(0.002);
            }
            let id = begin(&mut h, data);
            let old: Vec<_> = h
                .events
                .instance(id)
                .unwrap()
                .voices
                .iter()
                .map(|voice| voice.monitor.clone())
                .collect();
            let clip = h.clips["long"].get().unwrap();
            let blocker = h
                .audio
                .play(
                    &*clip,
                    &PlayOptions {
                        priority: 255,
                        volume: 0.25,
                        looping: true,
                        ..Default::default()
                    },
                )
                .unwrap();
            h.render(1);
            h.tick();
            assert!(
                old.iter()
                    .all(|voice| voice.read().state == PlaybackState::Virtualized)
            );
            h.events.trigger_transition(id, "to-chorus", None).unwrap();
            h.tick();
            while let Ok(command) = h.receiver.try_recv() {
                h.engine.apply_command(command).unwrap();
            }
            let mut output = [0.0; 512];
            let operations =
                acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                    h.engine.render(&mut output, 256, 2, 48_000);
                });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            h.engine.advance_clock(256);
            h.engine.drain_reclaims();
            h.tick();
            let start = if bridge { 146 } else { 50 };
            let status = h.events.transition_status(id).unwrap().unwrap();
            assert_eq!(status.phase, TransitionPhase::Started);
            assert_eq!(status.start_sample, Some(start));
            assert!(
                old.iter()
                    .all(|voice| voice.read().state == PlaybackState::Stopped)
            );
            let voices = &h.events.instance(id).unwrap().voices;
            assert_eq!(voices.len(), if layered { 2 } else { 1 });
            assert!(
                voices
                    .iter()
                    .all(|voice| voice.monitor.read().state == PlaybackState::Virtualized)
            );
            let position = 0.75 + (273 - start) as f64 / 48_000.0;
            assert!((h.events.timeline_position(id) - position).abs() < 1e-8);
            let markers: Vec<_> = h
                .events
                .drain_notices()
                .filter_map(|notice| match notice {
                    AudioNotice::Marker {
                        marker, dsp_sample, ..
                    } => Some((marker, dsp_sample)),
                    _ => None,
                })
                .collect();
            assert_eq!(markers, [(1, start), (2, start + 48)]);
            let level = 0.125 * std::f32::consts::FRAC_1_SQRT_2;
            assert!(output.iter().all(|sample| (*sample - level).abs() < 1e-6));
            h.audio.stop(blocker, Fade::NONE).unwrap();
            let output = h.render(1);
            h.tick();
            let level = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
            assert!(output.iter().all(|sample| (*sample - level).abs() < 1e-6));
            assert_eq!(
                h.events
                    .instance(id)
                    .unwrap()
                    .voices
                    .iter()
                    .filter(|voice| voice.monitor.read().state == PlaybackState::Playing)
                    .count(),
                1
            );
            assert!((h.events.timeline_position(id) - position - 1.0 / 48_000.0).abs() < 1e-8);
        }
    }
}
