use super::*;
use acacia_audio_mixer::midi::bank::MidiArticulation;
#[cfg(test)]
use acacia_audio_mixer::midi::bank::MidiSampleBank;
use acacia_audio_mixer::midi::bank::MidiSampleLoop;
use acacia_audio_mixer::midi::sampler::recording::{BorrowedMidiSampler, RecordedMidiSampler};
use acacia_audio_mixer::sampler::SamplerInternal;
use std::sync::Arc;

#[test]
fn sampler_recording_preserves_fractional_playheads_and_future_audio_exactly() {
    let sample = AudioClip::buffered(
        (0..257)
            .map(|index| (index as f32 * 0.317).sin())
            .collect::<Vec<_>>()
            .into(),
        44100,
        1,
        257,
        257.0 / 44100.0,
    );
    let mut instrument = bank(vec![region()], MidiArticulation::default()).instruments()[0].clone();
    instrument.regions[0].sample_options.loop_region = Some(MidiSampleLoop {
        start_frame: 13,
        length_frames: 239,
    });
    instrument.articulation.amplitude.attack_seconds = 0.0317;
    instrument.articulation.pitch_envelope_cents = 317.31;
    instrument.articulation.pitch.decay_seconds = 0.1713;
    instrument.articulation.pitch.sustain = 0.37;
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![sample],
        vec![instrument],
        Default::default(),
    )
    .unwrap();
    for key in 60..80 {
        let mut sampler = Sampler::new(
            &acacia_audio_core::AudioMemory::default(),
            bank.clone(),
            None,
            48000,
            MidiSamplerOptions {
                max_voices: 2,
                ..Default::default()
            },
        )
        .unwrap();
        sampler.message(&[0x90, key, 93]);
        for frame in 0..317 {
            sampler.sample(frame, 1.13);
        }
        let json = serde_json::to_vec(&BorrowedMidiSampler::capture(&sampler)).unwrap();
        let saved: RecordedMidiSampler = serde_json::from_slice(&json).unwrap();
        let mut schedule = acacia_audio_mixer::clock::deadline::recording::ReplaySchedule::new(
            Arc::new(acacia_audio_mixer::clock::DspClock::new(48000)),
            &acacia_audio_core::AudioMemory::default(),
        );
        let mut restored = saved
            .prepare(
                48000,
                &mut schedule,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
        assert_eq!(
            sampler.engine.slots[0].note.unwrap().position.to_bits(),
            restored.engine.slots[0].note.unwrap().position.to_bits(),
            "key {key}"
        );
        for frame in 317..1317 {
            let expected = sampler.sample(frame, 1.13).map(f32::to_bits);
            assert_eq!(
                restored.sample(frame, 1.13).map(f32::to_bits),
                expected,
                "key {key}, frame {frame}"
            );
        }
    }
}
