use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_midi::bank::MidiArticulation;

#[cfg(test)]
use acacia_audio_midi::bank::MidiSampleBank;
use acacia_audio_midi::bank::MidiSampleLoop;
#[cfg(test)]
use acacia_audio_midi::file::MidiFileTimeline;
use acacia_audio_midi::sampler::SamplerInternal;
use std::hint::black_box;

const RATE: u32 = 48_000;

fn tone_bank() -> MidiSampleBank {
    let frames = 256;
    let samples = (0..frames)
        .map(|index| (index as f32 * std::f32::consts::TAU / frames as f32).sin() * 0.25)
        .collect::<Vec<_>>();
    let mut instrument =
        acacia_audio_midi::engine::bank_instruments(&bank(vec![region()], MidiArticulation::default()))[0].clone();
    instrument.regions[0].sample_options.loop_region = Some(MidiSampleLoop {
        start_frame: 0,
        length_frames: frames,
    });
    MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![AudioClip::buffered(
            samples.into(),
            RATE,
            1,
            frames,
            frames as f64 / f64::from(RATE),
        )],
        vec![instrument],
        Default::default(),
    )
    .unwrap()
}

fn fresh(bank: &MidiSampleBank, file: Option<MidiFileTimeline>, voices: u16) -> Box<Sampler> {
    Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank.clone(),
        file,
        RATE,
        MidiSamplerOptions {
            max_voices: voices,
            ..Default::default()
        },
    )
    .unwrap()
}

fn delta(track: &mut Vec<u8>, mut ticks: u32) {
    let mut bytes = [0; 5];
    let mut index = bytes.len() - 1;
    bytes[index] = (ticks & 127) as u8;
    while ticks > 127 {
        ticks >>= 7;
        index -= 1;
        bytes[index] = (ticks & 127) as u8 | 128;
    }
    track.extend_from_slice(&bytes[index..]);
}

fn sustained_file(notes: u8, seconds: u32) -> MidiFileTimeline {
    let mut track = Vec::new();
    for note in 0..notes {
        track.extend_from_slice(&[0, 0x90, 48 + note, 100]);
    }
    delta(&mut track, seconds * 100);
    track.extend_from_slice(&[0xff, 0x2f, 0]);
    timeline(&track, RATE)
}

#[test]
fn midi_sampler_render_and_seek_keep_finite_signals_and_exact_positions() {
    let bank = tone_bank();
    for notes in [1, 16, 32, 64] {
        let mut sampler = fresh(&bank, None, notes);
        for note in 0..notes as u8 {
            sampler.message(&[0x90, 36 + note, 100]);
        }
        let mut block = [[0.0; 2]; 512];
        for iteration in 0..96 {
            for (frame, out) in block.iter_mut().enumerate() {
                *out = sampler.sample((iteration * 512 + frame) as u64, 1.0);
            }
            black_box(&block);
            assert!(block.iter().flatten().all(|value| value.is_finite()));
        }
        assert!(block.iter().flatten().any(|value| value.abs() > 0.001));
    }
    for (notes, seconds) in [(0, 600), (1, 30), (32, 30)] {
        let file = sustained_file(notes, seconds);
        let mut sampler = fresh(&bank, Some(file.clone()), 32);
        sampler.seek_file(file.info().duration_frames, 1.0).unwrap();
        assert_eq!(sampler.elapsed(), file.info().duration_frames);
        assert!(sampler.sample(0, 1.0).iter().all(|value| value.is_finite()));
    }
}

#[test]
#[cfg(feature = "wav")]
#[ignore = "requires ACACIA_MIDI_DLS_PATH pointing to a locally licensed DLS bank"]
fn midi_sampler_external_bank_renders_every_instrument() {
    let path = std::env::var_os("ACACIA_MIDI_DLS_PATH").expect("external DLS bank path");
    let bytes = std::fs::read(path).expect("read external DLS bank");
    let bank = MidiSampleBank::from_dls(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiBankOptions::default(),
    )
    .unwrap();
    let mut audible = 0;
    let mut peak = 0.0_f32;
    for instrument in acacia_audio_midi::engine::bank_instruments(&bank) {
        let region = &instrument.regions[0];
        let key = region.sample_options.root_key.clamp(region.keys.low, region.keys.high);
        let channel = if instrument.drums { 9 } else { 0 };
        let mut sampler = fresh(&bank, None, 32);
        sampler.message(&[0xb0 | channel, 0, (instrument.bank >> 7) as u8]);
        sampler.message(&[0xb0 | channel, 32, (instrument.bank & 127) as u8]);
        sampler.message(&[0xc0 | channel, instrument.program]);
        sampler.message(&[0x90 | channel, key, region.velocities.high.max(1)]);
        let mut instrument_peak = 0.0_f32;
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            for frame in 0..24_000 {
                let sample = sampler.sample(frame, 1.0);
                assert!(
                    sample.iter().all(|value| value.is_finite()),
                    "{}: nonfinite output",
                    instrument.name
                );
                instrument_peak = instrument_peak.max(sample[0].abs()).max(sample[1].abs());
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert_eq!(
            sampler.engine.counters.unmapped, 0,
            "{}: unmapped region",
            instrument.name
        );
        if instrument_peak > 1e-6 {
            audible += 1;
        } else {
            eprintln!(
                "Silent bank={} program={} drums={} instrument={}",
                instrument.bank, instrument.program, instrument.drums, instrument.name
            );
        }
        peak = peak.max(instrument_peak);
    }
    eprintln!(
        "MIDI external bank: {audible}/{} instruments audible, peak={peak:.6}",
        acacia_audio_midi::engine::bank_instruments(&bank).len()
    );
    assert!(audible > 0);
}
