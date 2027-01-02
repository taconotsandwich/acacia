use acacia_audio_core::engine::AudioClipInternal;
use std::hint::black_box;

use acacia_audio_core::{AudioMemory, clip::AudioClip};
use acacia_audio_midi::sampler::{Sampler, SamplerInternal};
use acacia_audio_midi::{
    bank::MidiArticulation, bank::MidiBankOptions, bank::MidiInstrument, bank::MidiKeyRange, bank::MidiRegion,
    bank::MidiSampleBank, bank::MidiSampleLoop, bank::MidiSampleOptions, file::MidiFile, file::MidiFileOptions,
    file::MidiFileTimeline, sampler::MidiSamplerOptions,
};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use criterion::{BatchSize, Criterion, criterion_main};

const RATE: u32 = 48_000;
const FRAMES: usize = 512;
const BLOCKS: usize = 96;

fn tone_bank() -> MidiSampleBank {
    let frames = 256;
    let samples = (0..frames)
        .map(|index| (index as f32 * std::f32::consts::TAU / frames as f32).sin() * 0.25)
        .collect::<Vec<_>>();
    MidiSampleBank::new(
        &AudioMemory::default(),
        vec![AudioClip::buffered(
            samples.into(),
            RATE,
            1,
            frames,
            frames as f64 / f64::from(RATE),
        )],
        vec![
            MidiInstrument::default()
                .with_bank(0)
                .with_program(0)
                .with_drums(false)
                .with_name("tone")
                .with_regions(vec![
                    MidiRegion::default()
                        .with_keys(MidiKeyRange::default())
                        .with_velocities(MidiKeyRange::default())
                        .with_sample(0)
                        .with_sample_options(MidiSampleOptions::default().with_loop_region(MidiSampleLoop {
                            start_frame: 0,
                            length_frames: frames,
                        }))
                        .with_key_group(0)
                        .with_self_non_exclusive(false),
                ])
                .with_articulation(MidiArticulation::default()),
        ],
        MidiBankOptions::default(),
    )
    .expect("benchmark tone bank")
}

fn fresh(bank: &MidiSampleBank, file: Option<MidiFileTimeline>, voices: u16) -> Box<Sampler> {
    Sampler::new(
        &AudioMemory::default(),
        bank.clone(),
        file,
        RATE,
        MidiSamplerOptions::default().with_max_voices(voices),
    )
    .expect("benchmark MIDI sampler")
}

fn sustained_file(notes: u8, seconds: u32) -> MidiFileTimeline {
    let mut track = Vec::new();
    for note in 0..notes {
        track.extend_from_slice(&[0, 0x90, 48 + note, 100]);
    }
    let mut ticks = seconds * 100;
    let mut delta = [0; 5];
    let mut index = delta.len() - 1;
    delta[index] = (ticks & 127) as u8;
    while ticks > 127 {
        ticks >>= 7;
        index -= 1;
        delta[index] = (ticks & 127) as u8 | 128;
    }
    track.extend_from_slice(&delta[index..]);
    track.extend_from_slice(&[0xff, 0x2f, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x32MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    MidiFile::parse(&AudioMemory::default(), &bytes, MidiFileOptions::default())
        .expect("benchmark MIDI file")
        .create_timeline(0, RATE)
        .expect("benchmark MIDI timeline")
}

fn midi_sampler(c: &mut Criterion<Instructions>) {
    let bank = tone_bank();
    let mut group = c.benchmark_group("audio.midi-sampler");
    criterion_parameterized_cases!(
        group,
        [
            ("audio.midi-sampler.render.1", 1_u16),
            ("audio.midi-sampler.render.16", 16_u16),
            ("audio.midi-sampler.render.32", 32_u16),
            ("audio.midi-sampler.render.64", 64_u16),
        ],
        |b, &notes| {
            let mut sampler = fresh(&bank, None, notes);
            for note in 0..notes as u8 {
                sampler.message(&[0x90, 36 + note, 100]);
            }
            let mut block = [[0.0; 2]; FRAMES];
            b.iter(|| {
                for iteration in 0..BLOCKS {
                    for (frame, out) in block.iter_mut().enumerate() {
                        *out = sampler.sample((iteration * FRAMES + frame) as u64, 1.0);
                    }
                    black_box(&block);
                }
            });
            assert!(block.iter().flatten().all(|value| value.is_finite()));
            assert!(block.iter().flatten().any(|value| value.abs() > 0.001));
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("audio.midi-sampler.seek.600s.0", (0_u8, 600_u32)),
            ("audio.midi-sampler.seek.30s.1", (1_u8, 30_u32)),
            ("audio.midi-sampler.seek.30s.32", (32_u8, 30_u32)),
        ],
        |b, &(notes, seconds)| {
            let file = sustained_file(notes, seconds);
            let duration = file.info().duration_frames;
            b.iter_batched_ref(
                || fresh(&bank, Some(file.clone()), 32),
                |sampler| {
                    sampler
                        .seek_file(black_box(duration), 1.0)
                        .expect("benchmark MIDI seek");
                    black_box(sampler.elapsed());
                },
                BatchSize::SmallInput,
            );
        }
    );
    group.finish();
}

instruction_group!(benches, midi_sampler);
criterion_main!(benches);
