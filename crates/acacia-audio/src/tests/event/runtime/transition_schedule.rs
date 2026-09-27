use super::layer_seek::{begin, level};
use super::*;

fn replace(
    h: &mut Harness,
    old: &[VoiceId],
    at: u64,
    fade: Fade,
) -> (Vec<VoiceId>, Arc<crate::voice::group::GroupStart>) {
    let clip = AudioClip::buffered(vec![0.25; 4800].into(), 48_000, 1, 4800, 0.1);
    let options = PlayOptions {
        start_at: Some(at),
        fade_in: fade,
        ..Default::default()
    };
    h.audio
        .transition_event_group(
            old,
            &[(&clip, options.clone()), (&clip, options)],
            false,
            false,
            fade,
            crate::command::DuckingRamp::default(),
        )
        .unwrap()
}

fn start(h: &mut Harness) -> Vec<VoiceId> {
    h.clip("short", 4800);
    h.clip("long", 4800);
    let id = begin(h);
    h.render(16);
    h.events
        .instance(id)
        .unwrap()
        .voices
        .iter()
        .map(|voice| voice.id)
        .collect()
}

#[test]
fn future_transition_keeps_the_old_group_audible_until_its_clocked_fade() {
    for fade in [Fade::NONE, Fade::linear(0.002)] {
        let mut h = Harness::new(8);
        let old = start(&mut h);
        let (_, gate) = replace(&mut h, &old, 2400, fade);
        let output = h.render(2600);
        let fade_frames = fade.duration_samples(48_000) as usize;
        let jump = 2400 - 16;
        for sample in output[..(jump - fade_frames) * 2].iter() {
            level(*sample, 2.0);
        }
        if fade_frames != 0 {
            level(output[(jump - 1) * 2], 0.0);
        }
        level(output[(jump + fade_frames) * 2], 1.0);
        assert_eq!(gate.sample(), Some(2400));
    }
}

#[test]
fn postponing_a_transition_restores_the_original_group_until_the_new_fade() {
    let mut h = Harness::new(8);
    let old = start(&mut h);
    let (first, first_gate) = replace(&mut h, &old, 144, Fade::linear(0.002));
    h.render(96);
    assert_eq!(first_gate.sample(), None);
    let (_, next_gate) = replace(&mut h, &first, 600, Fade::linear(0.002));
    let output = h.render(600);
    assert!(first_gate.cancelled());
    assert_eq!(next_gate.sample(), Some(600));
    for sample in &output[96 * 2..(504 - 112) * 2] {
        level(*sample, 2.0);
    }
    level(output[(600 - 112 - 1) * 2], 0.0);
    level(output[(600 - 112 + 96) * 2], 1.0);
}

#[test]
fn a_nearby_future_boundary_shortens_the_fade_instead_of_moving_the_jump() {
    let mut h = Harness::new(8);
    let old = start(&mut h);
    let (_, gate) = replace(&mut h, &old, 48, Fade::linear(0.002));
    let output = h.render(256);
    assert_eq!(gate.sample(), Some(48));
    assert!(output[0] > 0.0);
    level(output[31 * 2], 0.0);
    assert!(output[32 * 2] > 0.0);
    level(output[(32 + 96) * 2], 1.0);
}
