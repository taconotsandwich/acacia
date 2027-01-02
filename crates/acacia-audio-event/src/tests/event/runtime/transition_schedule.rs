use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality;

use super::layer_seek::{begin, level};
use super::*;
use acacia_audio_clock::FadeInternal;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_voice::voice::time_stretch::processor::PreparedTimeStretchInternal;

fn replace(
    h: &mut Harness,
    old: &[AudioVoiceId],
    at: u64,
    fade: AudioFade,
) -> (
    acacia_audio_core::memory::vector::DspVec<AudioVoiceId>,
    Arc<acacia_audio_voice::voice::group::GroupStart>,
) {
    let clip = AudioClip::buffered(vec![0.25; 4800].into(), 48_000, 1, 4800, 0.1);
    let options = AudioPlayOptions {
        start_at: Some((at).into()),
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
            acacia_audio_mixer::command::DuckingRamp::default(),
            AudioTransitionLatePolicy::default(),
            false,
            None,
        )
        .map(|(ids, progress)| (ids, Arc::clone(&progress.start)))
        .unwrap()
}

fn start(h: &mut Harness) -> Vec<AudioVoiceId> {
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
    for fade in [AudioFade::IMMEDIATE, AudioFade::linear(0.002)] {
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
    let (first, first_gate) = replace(&mut h, &old, 144, AudioFade::linear(0.002));
    h.render(96);
    assert_eq!(first_gate.sample(), None);
    let (_, next_gate) = replace(&mut h, &first, 600, AudioFade::linear(0.002));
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
    let (_, gate) = replace(&mut h, &old, 48, AudioFade::linear(0.002));
    let output = h.render(256);
    assert_eq!(gate.sample(), Some(48));
    assert!(output[0] > 0.0);
    level(output[31 * 2], 0.0);
    assert!(output[32 * 2] > 0.0);
    level(output[(32 + 96) * 2], 1.0);
}

#[test]
fn pending_transition_validates_processing_format_and_quality_before_mutating() {
    use acacia_audio_voice::voice::time_stretch::PreparedTimeStretch;
    let mut h = Harness::new(8);
    let old = start(&mut h);
    let (next, gate) = replace(&mut h, &old, 2400, AudioFade::IMMEDIATE);
    h.render(1);
    assert_eq!(gate.sample(), None);
    let options = AudioTimeStretchOptions {
        tempo: 0.5,
        ..Default::default()
    };
    let command = |channels, sample_rate| AudioCommand::SetVoiceTimeStretch {
        voice_id: next[0],
        options,
        prepared: Some(
            PreparedTimeStretch::new(
                options,
                channels,
                sample_rate,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ),
    };
    h.engine.apply_command(command(2, 48_000)).unwrap();
    h.engine.apply_command(command(1, 44_100)).unwrap();
    assert_eq!(h.engine.diagnostics().voices_rejected, 2);
    h.engine.apply_command(command(1, 48_000)).unwrap();
    h.engine
        .apply_command(AudioCommand::SetVoiceTimeStretch {
            voice_id: next[0],
            options: AudioTimeStretchOptions {
                quality: AudioTimeStretchQuality::HighQuality,
                ..options
            },
            prepared: None,
        })
        .unwrap();
    h.engine.apply_command(command(1, 48_000)).unwrap();
    assert_eq!(h.engine.diagnostics().voices_rejected, 4);
    h.engine
        .apply_command(AudioCommand::SetVoiceTimeStretch {
            voice_id: next[0],
            options: AudioTimeStretchOptions { tempo: 0.75, ..options },
            prepared: None,
        })
        .unwrap();
    let output = h.render(2600);
    assert_eq!(h.engine.diagnostics().voices_rejected, 4);
    assert_eq!(gate.sample(), Some(2400));
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert!(output[2400 * 2..].iter().any(|sample| *sample > 0.0));
}
