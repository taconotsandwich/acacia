use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::resample::{ResampleHistory, ResampleScratch, SourceRates, step_source_frame};
use acacia_audio_core::{AudioClip, AudioMemory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const OUTPUT_RATE: u32 = 48_000;
/// -120 dBFS.
const INAUDIBLE: f32 = 1e-6;

/// Decaying partials and a noisy attack, struck again every 1,500 frames.
fn music(frames: usize, channels: usize) -> Vec<f32> {
    let mut noise = 0x2545_F491_u32;
    let mut samples = Vec::with_capacity(frames * channels);
    for frame in 0..frames {
        let since = (frame % 1_500) as f32;
        for channel in 0..channels {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let attack = (noise as f32 / u32::MAX as f32 - 0.5) * (-since / 40.0).exp();
            let partials: f32 = (1..6)
                .map(|partial| (frame as f32 * 0.031 * partial as f32 + channel as f32).sin() / partial as f32)
                .sum();
            samples.push(0.3 * partials * (-since / 700.0).exp() + 0.4 * attack);
        }
    }
    samples
}

/// The clip computed one frame at a time: each frame reads its own window,
/// runs the filter once and moves the source position by one step.
struct FrameByFrame<'a> {
    samples: &'a [f32],
    channels: usize,
    looping: bool,
    clip_rate: u32,
    position: usize,
    phase: f64,
    history: ResampleHistory,
    scratch: ResampleScratch,
    playing: bool,
}

impl<'a> FrameByFrame<'a> {
    fn new(samples: &'a [f32], channels: usize, clip_rate: u32, looping: bool) -> Self {
        Self {
            samples,
            channels,
            looping,
            clip_rate,
            position: 0,
            phase: 0.0,
            history: ResampleHistory::new(
                acacia_audio_core::PreparedResampleHistory::new(channels as u16, &AudioMemory::default()).unwrap(),
            ),
            scratch: ResampleScratch::new(&AudioMemory::default()).unwrap(),
            playing: true,
        }
    }

    fn restart(&mut self) {
        self.position = 0;
        self.phase = 0.0;
        self.history.clear();
        self.playing = true;
    }

    fn sample(&mut self, rate: f32) -> (Vec<f32>, bool) {
        let mut output = vec![0.0; self.channels];
        if !self.playing || rate <= 0.0 || !rate.is_finite() {
            return (output, false);
        }
        let frames = self.samples.len() / self.channels;
        let rate = f64::from(self.clip_rate) * f64::from(rate.min(4.0));
        let window = SourceRates::PerFrame(&[rate]).input_frames(1, self.phase, OUTPUT_RATE);
        let input: Vec<f32> = (self.position..self.position + window)
            .map(|frame| if self.looping { frame % frames } else { frame })
            .take_while(|frame| *frame < frames)
            .flat_map(|frame| self.samples[frame * self.channels..][..self.channels].iter().copied())
            .collect();
        convert_source_format_into(
            &input,
            ResampleSpec {
                mix_matrix: None,
                render_samples: true,
                history: self.history.samples(),
                input_channels: self.channels,
                source_rate: SourceRates::PerFrame(&[rate]),
                output_rate: OUTPUT_RATE,
                source_phase: self.phase,
                output_channels: self.channels,
                max_output_frames: 1,
            },
            &mut output,
            &mut self.scratch,
        );
        let (consumed, phase) = step_source_frame(0, self.phase, rate / f64::from(OUTPUT_RATE));
        self.history.advance(&input, consumed, self.channels);
        self.phase = phase;
        self.position += consumed;
        if self.looping {
            self.position %= frames;
        }
        let ended = self.position >= frames;
        self.playing &= !ended;
        (output, ended)
    }
}

fn graph_clip(samples: &[f32], channels: usize, clip_rate: u32, looping: bool) -> Box<MixerGraphClip> {
    let frames = (samples.len() / channels) as u64;
    let clip = AudioClip::buffered(
        samples.into(),
        clip_rate,
        channels as u16,
        frames,
        frames as f64 / f64::from(clip_rate),
    );
    MixerGraphClip::new(&clip, OUTPUT_RATE, looping, true, None, &AudioMemory::default()).unwrap()
}

/// Plays both for `frames` frames at the rates given, and compares the
/// samples, the frame the clip ends on and the silence after it.
fn assert_matches(
    clip: &mut MixerGraphClip,
    reference: &mut FrameByFrame<'_>,
    frames: usize,
    rate: impl Fn(usize) -> f32,
    context: &str,
) {
    let mut output = vec![f32::NAN; reference.channels];
    for frame in 0..frames {
        let (ended, underruns) = clip.sample(frame as u64, rate(frame), &mut output);
        let (expected, expected_end) = reference.sample(rate(frame));
        for (actual, expected) in output.iter().zip(&expected) {
            assert!(
                (actual - expected).abs() < INAUDIBLE,
                "{context}, frame {frame}: {actual} vs {expected}"
            );
        }
        assert_eq!((ended, underruns), (expected_end, 0), "{context}, frame {frame}");
    }
}

#[test]
fn blocks_match_the_clip_computed_frame_by_frame_at_every_rate_loop_and_end() {
    for channels in [1, 2, 12] {
        let samples = music(3_000, channels);
        for clip_rate in [48_000, 44_100, 96_000] {
            for length in [101, 3_000] {
                let samples = &samples[..length * channels];
                for looping in [false, true] {
                    for rate in [1.0, 0.5, 0.37, 1.3, 4.0] {
                        let mut clip = graph_clip(samples, channels, clip_rate, looping);
                        let mut reference = FrameByFrame::new(samples, channels, clip_rate, looping);
                        let context =
                            format!("{channels} channels at {clip_rate}, {length} frames, rate {rate}, {looping}");
                        assert_matches(&mut clip, &mut reference, 2_500, |_| rate, &context);
                    }
                }
            }
        }
    }
}

#[test]
fn a_rate_change_takes_effect_on_its_own_frame() {
    let samples = music(3_000, 2);
    // Held long enough for whole blocks, changed inside one, moved on every
    // frame, paused, and refused where it is no rate.
    let rate = |frame: usize| match frame {
        0..200 => 1.0,
        200..777 => 1.25,
        777..900 => 0.8 + (frame as f32 * 0.1).sin() * 0.3,
        900..950 => 0.0,
        950..1_300 => 1.0,
        1_300..1_310 => f32::NAN,
        1_310..1_311 => 3.0,
        1_311..1_800 => 1.0,
        _ if frame.is_multiple_of(70) => 0.9,
        _ => 0.5,
    };
    for clip_rate in [48_000, 44_100] {
        for looping in [false, true] {
            let mut clip = graph_clip(&samples, 2, clip_rate, looping);
            let mut reference = FrameByFrame::new(&samples, 2, clip_rate, looping);
            let context = format!("clip at {clip_rate}, looping {looping}");
            assert_matches(&mut clip, &mut reference, 4_000, rate, &context);
        }
    }
}

#[test]
fn a_restart_or_stop_inside_a_block_takes_effect_on_the_next_frame() {
    let samples = music(3_000, 1);
    for clip_rate in [48_000, 44_100] {
        let mut clip = graph_clip(&samples, 1, clip_rate, false);
        let mut reference = FrameByFrame::new(&samples, 1, clip_rate, false);
        for frames in [300, 1, 63, 64, 65, 500] {
            assert_matches(&mut clip, &mut reference, frames, |_| 1.0, "before the restart");
            clip.restart();
            reference.restart();
        }
        assert_matches(&mut clip, &mut reference, 333, |_| 1.0, "before the stop");
        clip.stop();
        reference.playing = false;
        assert_matches(&mut clip, &mut reference, 100, |_| 1.0, "stopped");
        clip.restart();
        reference.restart();
        assert_matches(&mut clip, &mut reference, 100, |_| 1.0, "after the stop");
    }
}

#[test]
fn a_snapshot_inside_a_block_holds_the_frames_played_and_no_more() {
    let clip_of = |channels: usize, clip_rate: u32| graph_clip(&music(1_000, channels), channels, clip_rate, true);
    for (channels, clip_rate) in [(1, 48_000), (2, 44_100), (12, 44_100)] {
        for played in [0, 1, 5, 130, 1_234] {
            let mut clip = clip_of(channels, clip_rate);
            let mut output = vec![0.0; channels];
            for frame in 0..played {
                clip.sample(frame, 1.0, &mut output);
            }
            let mut bytes = Vec::new();
            assert_eq!(clip.write_snapshot(&mut bytes).unwrap(), bytes.len());
            assert_eq!(clip.snapshot_size().unwrap(), bytes.len());
            // A clip at a standstill has no block, so its voice is the state.
            clip.leave_block();
            let mut settled = Vec::new();
            clip.write_snapshot(&mut settled).unwrap();
            assert_eq!(bytes, settled, "{channels} channels, {played} frames");
            let mut resumed = clip_of(channels, clip_rate);
            resumed.sample(0, 1.0, &mut output);
            resumed.sample(1, 1.0, &mut output);
            resumed.load_snapshot(&bytes).unwrap();
            let mut expected = vec![0.0; channels];
            for frame in 0..300 {
                clip.sample(frame, 1.0, &mut expected);
                resumed.sample(frame, 1.0, &mut output);
                assert_eq!(output, expected, "{channels} channels, {played} + {frame} frames");
            }
        }
    }
}

#[test]
fn the_fastest_clip_fills_a_block_without_touching_the_allocator() {
    for channels in [1, 64] {
        let samples = music(40_000, channels);
        let mut clip = graph_clip(&samples, channels, 192_000, true);
        let mut output = vec![0.0; channels];
        let operations = measure_memory_operations(|| {
            for frame in 0..600 {
                let rate = if frame < 400 { 4.0 } else { 0.25 + frame as f32 * 1e-3 };
                clip.sample(frame, rate, &mut output);
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_ne!(output[0], 0.0);
    }
}

#[test]
fn a_block_doubles_while_the_rate_holds_and_starts_over_when_it_moves() {
    let samples = music(3_000, 1);
    let mut clip = graph_clip(&samples, 1, OUTPUT_RATE, false);
    let mut output = [0.0];
    let mut requested = |rate: f32, frames: usize| {
        (0..frames)
            .map(|frame| {
                clip.sample(frame as u64, rate, &mut output);
                clip.block.requested
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(requested(1.0, 7), [1, 2, 2, 4, 4, 4, 4]);
    assert_eq!(requested(1.0, 200).last(), Some(&MAX_BLOCK_FRAMES));
    assert_eq!(requested(0.5, 3), [1, 2, 2]);
    assert_eq!(requested(0.75, 1), [1]);
    assert_eq!(requested(0.5, 1), [1]);
}
