use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioMemory};

const RATE: u32 = 48_000;

fn curve(frames: usize, channels: usize) -> Vec<f32> {
    (0..frames * channels)
        .map(|index| {
            let frame = (index / channels + 1) as f32;
            frame * frame * 0.001 + (index % channels) as f32 * 0.25
        })
        .collect()
}

fn graph_clip(samples: &[f32], channels: u16, looping: bool) -> Box<MixerGraphClip> {
    let frames = (samples.len() / usize::from(channels)) as u64;
    let clip = AudioClip::buffered(samples.into(), RATE, channels, frames, frames as f64 / f64::from(RATE));
    MixerGraphClip::new(&clip, RATE, looping, true, None, &AudioMemory::default()).unwrap()
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn a_looping_clip_at_the_output_rate_plays_its_own_frames_across_the_loop() {
    let samples = curve(10, 2);
    let mut clip = graph_clip(&samples, 2, true);
    for step in 0..25 {
        let mut frame = [f32::NAN; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let (finished, underruns) = clip.sample(step as u64, 1.0, &mut frame);
        let source = &samples[step % 10 * 2..][..2];
        assert_eq!(bits(&frame[..2]), bits(source), "step {step}");
        assert!(frame[2..].iter().all(|sample| sample.to_bits() == 0), "step {step}");
        assert_eq!((finished, underruns), (false, 0), "step {step}");
    }
}

#[test]
fn a_clip_at_the_output_rate_ends_on_its_last_frame_and_is_silent_after_it() {
    let samples = curve(5, 1);
    let mut clip = graph_clip(&samples, 1, false);
    let mut frame = [f32::NAN];
    for (step, source) in samples.iter().enumerate() {
        let (finished, underruns) = clip.sample(step as u64, 1.0, &mut frame);
        assert_eq!(frame[0].to_bits(), source.to_bits(), "step {step}");
        assert_eq!((finished, underruns), (step == 4, 0), "step {step}");
    }
    frame[0] = f32::NAN;
    assert_eq!(clip.sample(5, 1.0, &mut frame), (false, 0));
    assert_eq!(frame[0].to_bits(), 0);
}

#[test]
fn frames_at_the_output_rate_leave_the_clip_where_twice_as_many_at_half_rate_do() {
    let samples = curve(4_096, 1);
    let mut whole = graph_clip(&samples, 1, false);
    let mut half = graph_clip(&samples, 1, false);
    let mut expected = [0.0];
    let mut actual = [0.0];
    for step in 0..40 {
        whole.sample(step, 1.0, &mut actual);
    }
    for step in 0..80 {
        half.sample(step, 0.5, &mut expected);
    }
    for (step, rate) in (0..96).map(|step| (step, if step < 64 { 0.75 } else { 1.0 })) {
        let expected_end = half.sample(80 + step, rate, &mut expected);
        let actual_end = whole.sample(40 + step, rate, &mut actual);
        assert_eq!(bits(&actual), bits(&expected), "step {step}");
        assert_eq!(actual_end, expected_end, "step {step}");
        assert_ne!(actual[0], 0.0, "step {step}");
    }
}

#[test]
fn the_output_rate_between_two_source_frames_still_interpolates() {
    let samples = curve(4_096, 1);
    let mut clip = graph_clip(&samples, 1, false);
    let mut frame = [0.0];
    for step in 0..65 {
        clip.sample(step, 0.5, &mut frame);
    }
    let (finished, underruns) = clip.sample(65, 1.0, &mut frame);
    assert_ne!(frame[0].to_bits(), samples[32].to_bits());
    assert!(samples[31] < frame[0] && frame[0] < samples[34], "{}", frame[0]);
    assert_eq!((finished, underruns), (false, 0));
}
