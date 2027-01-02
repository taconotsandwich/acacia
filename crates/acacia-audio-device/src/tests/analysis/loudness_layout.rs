use super::*;
use crate::{AudioMixer, AudioState};
use acacia_audio_analysis::{
    AudioClipAnalysis, AudioClipAnalysisOptions, AudioClipAnalysisState, AudioLoudnessSnapshot, LoudnessAnalyzer,
};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioBusId, AudioClip, AudioSpeaker, AudioSpeakerLayout};
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

fn measure(layout: &AudioSpeakerLayout, samples: &[f32]) -> AudioLoudnessSnapshot {
    let mut analyzer = LoudnessAnalyzer::new(RATE, layout, None).unwrap();
    feed(&mut analyzer, samples, layout.channels(), RATE, 0);
    read(&analyzer.shared())
}

#[test]
fn named_speakers_keep_their_weights_when_reordered() {
    let speakers = [
        AudioSpeaker::TopBackRight,
        AudioSpeaker::LowFrequency,
        AudioSpeaker::SideLeft,
        AudioSpeaker::BackRight,
        AudioSpeaker::FrontLeft,
    ];
    for reverse in [false, true] {
        let mut order = speakers.to_vec();
        if reverse {
            order.reverse();
        }
        let layout = AudioSpeakerLayout::new(order.clone()).unwrap();
        for (channel, speaker) in order.into_iter().enumerate() {
            let samples = tone(HZ, -23.0, 0.5, layout.channels(), &[channel], RATE);
            let snapshot = measure(&layout, &samples);
            assert_true_peak(snapshot.true_peak_dbtp, -23.0);
            let expected = match speaker {
                AudioSpeaker::LowFrequency => f32::NEG_INFINITY,
                AudioSpeaker::SideLeft => -26.0 + 10.0 * 1.41_f32.log10(),
                _ => -26.0,
            };
            for value in [snapshot.momentary_lufs, snapshot.integrated_lufs] {
                if expected.is_finite() {
                    assert_close(value, expected, 0.1, "speaker loudness");
                } else {
                    assert_eq!(value, expected);
                }
            }
        }
    }
}

#[test]
fn wide_channels_and_reset_match_mono_without_render_allocations() {
    let mono = measure(&AudioSpeakerLayout::mono(), &tone(HZ, -23.0, 0.5, 1, &[0], RATE));
    for channels in [12, 64] {
        let layout = AudioSpeakerLayout::discrete(channels).unwrap();
        let mut analyzer = LoudnessAnalyzer::new(RATE, &layout, None).unwrap();
        let shared = analyzer.shared();
        let channels = usize::from(channels);
        let samples = tone(HZ, -23.0, 0.5, channels, &[channels - 1], RATE);
        for _ in 0..2 {
            let operations = measure_memory_operations(|| {
                feed(&mut analyzer, &samples, channels, RATE, 0);
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            let snapshot = read(&shared);
            assert_eq!(snapshot.momentary_lufs, mono.momentary_lufs);
            assert_eq!(snapshot.integrated_lufs, mono.integrated_lufs);
            assert_eq!(snapshot.true_peak_dbtp, mono.true_peak_dbtp);
            shared.request_reset();
        }
    }
}

#[test]
fn mismatched_callback_width_cannot_change_a_prepared_measurement() {
    let mut analyzer = LoudnessAnalyzer::new(RATE, &AudioSpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &stereo(-23.0, 0.5), 2, RATE, 0);
    let before = read(&shared);
    for channels in [0, 1, 3, 65] {
        analyzer.analyze(&[1.0; 65], channels, 44_100, 90_000);
        assert_eq!(read(&shared), before);
    }
}

#[test]
fn offline_clips_and_live_bus_taps_use_their_declared_layout() {
    let layouts = [
        AudioSpeakerLayout::new(vec![AudioSpeaker::LowFrequency, AudioSpeaker::SideRight]).unwrap(),
        AudioSpeakerLayout::surround_7_1_4(),
        AudioSpeakerLayout::discrete(64).unwrap(),
    ];
    for layout in layouts {
        let channels = layout.channels();
        let samples = tone(HZ, -23.0, 0.5, channels, &[channels - 1], RATE);
        let reference = measure(&layout, &samples);
        let config = AudioMixerSettings {
            mix_layout: Some(layout.clone()),
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(4);
        let audio = AudioState::new(sender, &config);
        let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        mixer.start_loudness(AudioBusId::MASTER).unwrap();
        let AudioCommand::SetBusAnalyzer {
            analyzer: Some(mut tap),
            ..
        } = receiver.try_recv().unwrap()
        else {
            panic!("expected the bus tap");
        };
        tap.analyze(&samples, channels, RATE, 0);
        assert_eq!(mixer.loudness(AudioBusId::MASTER).unwrap(), reference);

        let frames = samples.len() / channels;
        let clip = AudioClip::buffered(samples.into(), RATE, channels as u16, frames as u64, 0.5)
            .with_speaker_layout(layout)
            .unwrap();
        let mut job = AudioClipAnalysis::new(
            &clip,
            &AudioClipAnalysisOptions::default(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        while job.step(777).unwrap().state != AudioClipAnalysisState::Finished {}
        let offline = job.loudness().unwrap();
        assert_eq!(offline.momentary_lufs, reference.momentary_lufs);
        assert_eq!(offline.integrated_lufs, reference.integrated_lufs);
        assert_eq!(offline.true_peak_dbtp, reference.true_peak_dbtp);
    }
}
