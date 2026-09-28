use crate::{
    AudioClip, AudioConfig, AudioState, MixerEngine, PlayOptions, TimeStretchOptions,
    TimeStretchQuality,
};
use std::time::Instant;

#[test]
#[ignore = "measure full time-stretched voice callback cost on the validation host"]
fn processed_voice_callback_cost() {
    const RATE: u32 = 48_000;
    const FRAMES: usize = 512;
    const BLOCKS: usize = 4 * RATE as usize / FRAMES;
    let samples: Vec<_> = (0..RATE as usize)
        .flat_map(|frame| {
            let phase = std::f32::consts::TAU * 220.0 * frame as f32 / RATE as f32;
            let transient = if frame % 12_000 < 64 { 0.1 } else { 0.0 };
            [phase.sin() * 0.2 + transient, (phase * 1.5).sin() * 0.2]
        })
        .collect();
    let clip = AudioClip::buffered(samples.into(), RATE, 2, RATE as u64, 1.0);
    for quality in [
        TimeStretchQuality::LowLatency,
        TimeStretchQuality::Balanced,
        TimeStretchQuality::HighQuality,
    ] {
        for (tempo, transpose) in [
            (1.0, 0.0),
            (0.25, 24.0),
            (0.75, 7.0),
            (1.3, -7.0),
            (4.0, -24.0),
        ] {
            let config = AudioConfig::default();
            let (sender, receiver) = crossbeam_channel::bounded(8);
            let mut state = AudioState::new(sender, &config);
            let mut engine = MixerEngine::new_from_config(&config);
            let voice = state
                .play(
                    &clip,
                    &PlayOptions {
                        looping: true,
                        time_stretch: TimeStretchOptions {
                            tempo,
                            transpose_semitones: transpose,
                            quality,
                        },
                        ..Default::default()
                    },
                )
                .unwrap();
            engine.apply_command(receiver.recv().unwrap()).unwrap();
            let mut output = [0.0; FRAMES * 2];
            let mut times = Vec::with_capacity(BLOCKS);
            let operations = crate::test_allocation::measure_memory_operations(|| {
                for _ in 0..BLOCKS {
                    let start = Instant::now();
                    engine.render(std::hint::black_box(&mut output), FRAMES, 2, RATE);
                    times.push(start.elapsed().as_secs_f64() * 1e6);
                    engine.advance_clock(FRAMES as u64);
                    std::hint::black_box(&output);
                }
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            assert!(output.iter().all(|sample| sample.is_finite()));
            let startup = times[0];
            let total = times.iter().sum::<f64>();
            let stable = &mut times[8..];
            stable.sort_by(f64::total_cmp);
            eprintln!(
                "TIME_STRETCH quality={quality:?} tempo={tempo} transpose={transpose} channels=2 frames={FRAMES} startup_us={startup:.1} median_us={:.1} p95_us={:.1} max_us={:.1} budget_us={:.1} ms_per_second={:.1} lookahead_frames={}",
                stable[stable.len() / 2],
                stable[stable.len() * 95 / 100],
                stable.last().unwrap(),
                FRAMES as f64 * 1e6 / f64::from(RATE),
                total / (BLOCKS * FRAMES) as f64 * f64::from(RATE) / 1000.0,
                state.time_stretch_lookahead_frames(voice).unwrap(),
            );
        }
    }
}
