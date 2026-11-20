use crate::{
    AudioConfig, AudioState, MixerEngine, PlayOptions, TimeStretchOptions, TimeStretchQuality,
};
use acacia_audio_core::AudioClip;
use std::time::Instant;

#[derive(Clone, Copy)]
struct Case {
    quality: TimeStretchQuality,
    tempo: f32,
    transpose: f32,
    voices: usize,
    frames: usize,
    seconds: usize,
}

#[test]
#[ignore = "measure full time-stretched voice callback cost on the validation host"]
fn processed_voice_callback_cost() {
    #[cfg(target_os = "macos")]
    crate::output::configure_render_thread().expect("production render-worker QoS");
    const RATE: u32 = 48_000;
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
            measure(
                &clip,
                Case {
                    quality,
                    tempo,
                    transpose,
                    voices: 1,
                    frames: 512,
                    seconds: 4,
                },
            );
        }
        for voices in [4, 16] {
            for frames in [128, 256, 512, 1024] {
                measure(
                    &clip,
                    Case {
                        quality,
                        tempo: 0.75,
                        transpose: 7.0,
                        voices,
                        frames,
                        seconds: 4,
                    },
                );
            }
        }
    }
    measure(
        &clip,
        Case {
            quality: TimeStretchQuality::Balanced,
            tempo: 0.75,
            transpose: 7.0,
            voices: 4,
            frames: 512,
            seconds: 60,
        },
    );
}

fn measure(clip: &AudioClip, case: Case) {
    const RATE: u32 = 48_000;
    let Case {
        quality,
        tempo,
        transpose,
        voices,
        frames,
        seconds,
    } = case;
    let blocks = seconds * RATE as usize / frames;
    let config = AudioConfig {
        buffer_size: frames as u32,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(voices);
    let mut state = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let mut lookahead = 0;
    for _ in 0..voices {
        let voice = state
            .play(
                clip,
                &PlayOptions {
                    looping: true,
                    volume: 1.0 / voices as f32,
                    time_stretch: TimeStretchOptions {
                        tempo,
                        transpose_semitones: transpose,
                        quality,
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        lookahead = state.time_stretch_lookahead_frames(voice).unwrap();
    }
    let commands: Vec<_> = receiver.try_iter().collect();
    let mut commands = commands.into_iter();
    let mut output = vec![0.0; frames * 2];
    let mut times = Vec::with_capacity(blocks);
    let operations = crate::test_allocation::measure_memory_operations(|| {
        for block in 0..blocks {
            let start = Instant::now();
            if block == 0 {
                for command in commands.by_ref() {
                    engine.apply_command(command).unwrap();
                }
            }
            engine.render(std::hint::black_box(&mut output), frames, 2, RATE);
            times.push(start.elapsed().as_secs_f64() * 1e6);
            engine.advance_clock(frames as u64);
            std::hint::black_box(&output);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output.iter().all(|sample| sample.is_finite()));
    let startup = times[0];
    let total = times.iter().sum::<f64>();
    let budget = frames as f64 * 1e6 / f64::from(RATE);
    let overruns = times.iter().filter(|time| **time >= budget).count();
    let stable = &mut times[8..];
    stable.sort_by(f64::total_cmp);
    eprintln!(
        "TIME_STRETCH quality={quality:?} tempo={tempo} transpose={transpose} voices={voices} channels=2 frames={frames} seconds={seconds} startup_us={startup:.1} median_us={:.1} p95_us={:.1} max_us={:.1} budget_us={budget:.1} overruns={overruns} ms_per_second={:.1} lookahead_frames={lookahead}",
        stable[stable.len() / 2],
        stable[stable.len() * 95 / 100],
        stable.last().unwrap(),
        total / (blocks * frames) as f64 * f64::from(RATE) / 1000.0,
    );
}
