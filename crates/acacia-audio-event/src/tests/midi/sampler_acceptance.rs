use super::*;
use acacia_audio_mixer::sampler::SamplerInternal;
use std::{hint::black_box, time::Instant};

const RATE: u32 = 48_000;

fn tone_bank() -> MidiSampleBank {
    let frames = 256;
    let samples = (0..frames)
        .map(|index| (index as f32 * std::f32::consts::TAU / frames as f32).sin() * 0.25)
        .collect::<Vec<_>>();
    let mut instrument = bank(vec![region()], MidiArticulation::default()).instruments()[0].clone();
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
#[ignore = "manual sampler render/seek measurements; run with --ignored --nocapture"]
fn midi_sampler_render_and_seek_cost() {
    let bank = tone_bank();
    for notes in [1, 16, 32, 64] {
        let mut sampler = fresh(&bank, None, notes);
        for note in 0..notes as u8 {
            sampler.message(&[0x90, 36 + note, 100]);
        }
        let mut block = [[0.0; 2]; 512];
        let mut costs = Vec::with_capacity(96);
        let mut cpu_costs = Vec::with_capacity(96);
        for iteration in 0..96 {
            let cpu_start = crate::test_timing::thread_cpu();
            let start = Instant::now();
            for (frame, out) in block.iter_mut().enumerate() {
                *out = sampler.sample((iteration * 512 + frame) as u64, 1.0);
            }
            costs.push(start.elapsed().as_secs_f64() * 1000.0);
            if let (Some(start), Some(end)) = (cpu_start, crate::test_timing::thread_cpu()) {
                cpu_costs.push(end.saturating_sub(start).as_secs_f64() * 1000.0);
            }
            black_box(&block);
            assert!(block.iter().flatten().all(|value| value.is_finite()));
        }
        assert!(block.iter().flatten().any(|value| value.abs() > 0.001));
        let first = costs[0];
        costs.sort_by(f64::total_cmp);
        eprintln!(
            "MIDI render notes={notes}, 512/48000 frames: first={first:.3}ms mean={:.3}ms p95={:.3}ms max={:.3}ms",
            costs.iter().sum::<f64>() / costs.len() as f64,
            costs[costs.len() * 95 / 100],
            costs[costs.len() - 1]
        );
        if !cpu_costs.is_empty() {
            cpu_costs.sort_by(f64::total_cmp);
            eprintln!(
                "MIDI render thread CPU notes={notes}: mean={:.3}ms p95={:.3}ms max={:.3}ms",
                cpu_costs.iter().sum::<f64>() / cpu_costs.len() as f64,
                cpu_costs[cpu_costs.len() * 95 / 100],
                cpu_costs[cpu_costs.len() - 1]
            );
        }
    }
    for (notes, seconds) in [(0, 600), (1, 30), (32, 30)] {
        let file = sustained_file(notes, seconds);
        let mut sampler = fresh(&bank, Some(file.clone()), 32);
        let start = Instant::now();
        sampler.seek_file(file.duration_frames(), 1.0).unwrap();
        eprintln!(
            "MIDI seek notes={notes} seconds={seconds}: {:.3}ms",
            start.elapsed().as_secs_f64() * 1000.0
        );
        assert_eq!(sampler.elapsed(), file.duration_frames());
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
    for instrument in bank.instruments() {
        let region = &instrument.regions[0];
        let key = region
            .sample_options
            .root_key
            .clamp(region.keys.low, region.keys.high);
        let channel = if instrument.drums { 9 } else { 0 };
        let mut sampler = fresh(&bank, None, 32);
        sampler.message(&[0xb0 | channel, 0, (instrument.bank >> 7) as u8]);
        sampler.message(&[0xb0 | channel, 32, (instrument.bank & 127) as u8]);
        sampler.message(&[0xc0 | channel, instrument.program]);
        sampler.message(&[0x90 | channel, key, region.velocities.high.max(1)]);
        let mut instrument_peak = 0.0_f32;
        let memory = crate::test_allocation::measure_memory_operations(|| {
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
        bank.instruments().len()
    );
    assert!(audible > 0);
}
