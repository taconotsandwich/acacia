use super::*;
#[cfg(test)]
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_mixer::voice::monitor::VoiceMonitor;
use acacia_audio_mixer::voice::monitor::VoiceMonitorInternal;
use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;

#[test]
fn buffered_stretch_preserves_pcm_markers_and_live_controls_across_callback_sizes() {
    for quality in [
        TimeStretchQuality::LowLatency,
        TimeStretchQuality::Balanced,
        TimeStretchQuality::HighQuality,
    ] {
        for looping in [false, true] {
            let mut engines = std::array::from_fn::<_, 2, _>(|_| {
                MixerEngine::new_from_config(&AudioConfig::default())
            });
            let monitors = std::array::from_fn::<_, 2, _>(|_| {
                VoiceMonitor::new(
                    &[0.0, 1000.0 / 48_000.0, 1500.0 / 48_000.0],
                    48_000,
                    0.0,
                    0.0,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap()
            });
            let clip = tone(3000, 440.0);
            let mut settings = options(0.7, 7.0);
            settings.quality = quality;
            for (engine, monitor) in engines.iter_mut().zip(&monitors) {
                let mut voice = start(settings, monitor);
                voice.looping = looping;
                voice.loop_region = looping.then_some(1000..2000);
                play_ramp(engine, &clip, voice);
            }
            for block in 0..12 {
                settings.tempo = if block % 2 == 0 { 0.7 } else { 1.3 };
                settings.transpose_semitones = if block % 3 == 0 { -7.0 } else { 7.0 };
                for engine in &mut engines {
                    engine
                        .apply_command(AudioCommand::SetVoiceTimeStretch {
                            voice_id: VoiceId(1),
                            options: settings,
                            prepared: None,
                        })
                        .unwrap();
                }
                let mut batch = [0.0; 512];
                let mut single = [0.0; 512];
                let operations =
                    acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                        engines[0].render(&mut batch, 512, 1, 48_000);
                        engines[0].advance_clock(512);
                        for sample in &mut single {
                            engines[1].render(std::slice::from_mut(sample), 1, 1, 48_000);
                            engines[1].advance_clock(1);
                        }
                    });
                assert_eq!((operations.allocations, operations.deallocations), (0, 0));
                assert_eq!(
                    batch, single,
                    "{quality:?}, looping {looping}, block {block}"
                );
                assert_eq!(
                    monitors[0].position_seconds(),
                    monitors[1].position_seconds()
                );
                let events = monitors.each_ref().map(|monitor| {
                    std::iter::from_fn(|| monitor.poll_marker())
                        .map(|marker| (marker.index, marker.dsp_sample))
                        .collect::<Vec<_>>()
                });
                assert_eq!(events[0], events[1]);
            }
        }
    }
}
