use crate::AudioState;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::channels::AudioSpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioVoiceId, PreparedResampleHistory};
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality;

use super::*;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

struct Harness {
    audio: AudioState,
    mixer: MixerEngine,
    commands: Receiver<AudioCommand>,
    channels: usize,
}

impl Harness {
    fn new(channels: u16) -> Self {
        let config = AudioMixerSettings {
            buffer_size: 128,
            mix_layout: Some(AudioSpeakerLayout::for_channels(channels).unwrap()),
            physical_voices: 1,
            virtual_voices: 4,
            ..Default::default()
        };
        let (sender, commands) = crossbeam_channel::bounded(16);
        let audio = AudioState::new(sender, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        Self {
            audio,
            mixer,
            commands,
            channels: usize::from(channels),
        }
    }

    fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut output = vec![0.0; frames * self.channels];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut self.mixer, &self.commands);
            self.mixer.render(&mut output, frames, self.channels, 48_000);
            self.mixer.advance_clock(frames as u64);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        output
    }
}

fn signal(channels: u16, frames: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|frame| {
            (0..channels).map(move |channel| (frame as f32 * 0.071 + f32::from(channel) * 0.13).sin() * 0.25)
        })
        .collect()
}

fn play_buffer(h: &mut Harness, data: Vec<f32>, rate: u32, options: &AudioPlayOptions) -> AudioVoiceId {
    let frames = data.len() / h.channels;
    let source = AudioClip::buffered(
        data.into(),
        rate,
        h.channels as u16,
        frames as u64,
        frames as f64 / f64::from(rate),
    );
    h.audio.play(&source, options).unwrap()
}

#[test]
fn wide_clip_channels_match_independent_mono_resampling_and_time_stretch() {
    for channels in [12, 64] {
        for (rate, tempo) in [(48_000, 1.0), (32_000, 1.0), (32_000, 1.25)] {
            let pcm = signal(channels, 512);
            let options = AudioPlayOptions {
                looping: true,
                loop_region: Some(37..479),
                playback_rate: 1.137,
                time_stretch: AudioTimeStretchOptions {
                    tempo,
                    quality: AudioTimeStretchQuality::LowLatency,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut wide = Harness::new(channels);
            play_buffer(&mut wide, pcm.clone(), rate, &options);
            let mut references = [Harness::new(1), Harness::new(1)];
            for (reference, channel) in references.iter_mut().zip([0, usize::from(channels) - 1]) {
                let mono = pcm
                    .chunks_exact(usize::from(channels))
                    .map(|frame| frame[channel])
                    .collect();
                play_buffer(reference, mono, rate, &options);
            }
            let mut energy = 0.0;
            for block in 0..24 {
                let frames = [1, 7, 97][block % 3];
                let output = wide.render(frames);
                for (reference, channel) in references.iter_mut().zip([0, usize::from(channels) - 1]) {
                    let expected = reference.render(frames);
                    for (frame, expected) in output.chunks_exact(usize::from(channels)).zip(expected) {
                        assert!(
                            (frame[channel] - expected).abs() < 1e-6,
                            "channels={channels} rate={rate} tempo={tempo} channel={channel}"
                        );
                        energy += expected.abs();
                    }
                }
            }
            assert!(energy > 0.1);
        }
    }
}

#[test]
fn wide_pcm_keeps_history_during_virtualization_and_resets_it_on_flush() {
    for channels in [12, 64] {
        let mut actual = Harness::new(channels);
        let mut reference = Harness::new(channels);
        let options = AudioPcmStreamOptions {
            sample_rate: 44_100,
            channels,
            latency_ms: 30,
            priority: acacia_audio_core::AudioPriority::new(1),
            ..Default::default()
        };
        let mut writer = actual.audio.play_pcm_stream(options.clone()).unwrap();
        let mut expected_writer = reference.audio.play_pcm_stream(options).unwrap();
        let pcm = signal(channels, 512);
        assert_eq!(writer.write_interleaved(&pcm), 512);
        assert_eq!(expected_writer.write_interleaved(&pcm), 512);
        let high = play_buffer(
            &mut actual,
            vec![0.0; usize::from(channels) * 256],
            48_000,
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(255),
                looping: true,
                ..Default::default()
            },
        );
        for frames in [1, 7, 19] {
            actual.render(frames);
            reference.render(frames);
        }
        assert_eq!(
            acacia_audio_pcm::engine::pcm_stream_completion(&writer).playback_state(),
            AudioRenderState::Virtualized
        );
        actual.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
        assert_eq!(actual.render(29), reference.render(29));
        assert_eq!(
            acacia_audio_pcm::engine::pcm_stream_completion(&writer).playback_state(),
            AudioRenderState::Playing
        );
        for stream in [&mut writer, &mut expected_writer] {
            stream.flush().unwrap();
            let mut frame = vec![0.0; usize::from(channels)];
            frame[usize::from(channels) - 1] = 0.75;
            assert_eq!(stream.write_interleaved(&frame.repeat(64)), 64);
            stream.finish();
        }
        let output = actual.render(128);
        assert_eq!(output, reference.render(128));
        assert!(
            output
                .chunks_exact(usize::from(channels))
                .any(|frame| frame[usize::from(channels) - 1] > 0.5)
        );
        assert!(
            output
                .chunks_exact(usize::from(channels))
                .all(|frame| { frame[..usize::from(channels) - 1].iter().all(|sample| *sample == 0.0) })
        );
        assert!(writer.status().voice_finished);
        assert!(actual.mixer.drain_reclaims() >= 2);
    }
}

#[test]
fn raw_wide_commands_require_prepared_storage_and_reclaim_it_off_thread() {
    let mut h = Harness::new(64);
    for (id, prepared, accepted) in [
        (1, PreparedResampleHistory::default(), false),
        (
            2,
            PreparedResampleHistory::new(12, &acacia_audio_core::AudioMemory::default()).unwrap(),
            false,
        ),
        (
            3,
            PreparedResampleHistory::new(64, &acacia_audio_core::AudioMemory::default()).unwrap(),
            true,
        ),
    ] {
        let command = AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(id),
            source: VoiceSource::Buffer,
            clip_data: vec![0.25; 64 * 16].into(),
            clip_sample_rate: 32_000,
            clip_channels: 64,
            start: VoiceStart {
                resample_history: prepared,
                ..Default::default()
            },
        };
        h.commands = {
            let (sender, receiver) = crossbeam_channel::bounded(1);
            sender.send(command).unwrap();
            receiver
        };
        let output = h.render(7);
        assert_eq!(output.iter().any(|sample| *sample > 0.1), accepted);
        if accepted {
            assert!(h.render(32).iter().any(|sample| *sample > 0.1));
        }
        assert!(h.mixer.active_voices.is_empty());
        assert!(h.mixer.drain_reclaims() > 0);
    }
    assert!(PreparedResampleHistory::new(0, &acacia_audio_core::AudioMemory::default()).is_err());
    assert!(PreparedResampleHistory::new(65, &acacia_audio_core::AudioMemory::default()).is_err());
}
