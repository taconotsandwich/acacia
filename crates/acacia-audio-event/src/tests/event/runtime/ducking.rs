use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::concurrency::AudioConcurrencyRule;
use acacia_audio_mixer::event::concurrency::AudioConcurrencySettings;
use acacia_audio_mixer::event::ducking::AudioConcurrencyDucking;
use acacia_audio_mixer::event::ducking::AudioDuckingMode;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::AudioPlacement;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToScript;

fn configure(h: &mut Harness, group: &str, mode: AudioDuckingMode, recover: bool) {
    h.audio
        .configure_concurrency(
            group,
            AudioConcurrencySettings {
                max_count: 4,
                ducking: AudioConcurrencyDucking {
                    volume_scale: 0.5,
                    mode,
                    attack_seconds: 0.01,
                    recovery_seconds: 0.02,
                    can_recover: recover,
                },
                ..Default::default()
            },
        )
        .unwrap();
}

fn create(h: &mut Harness, name: &str, groups: &[&str], priority: u8) -> AudioEventId {
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.name = name.into();
    definition.concurrency = groups.iter().map(|group| (*group).into()).collect();
    definition.priority = acacia_audio_core::AudioPriority::new(priority);
    h.events.create(Arc::new(definition)).unwrap()
}

fn begin(h: &mut Harness, name: &str, groups: &[&str]) -> AudioEventId {
    let id = create(h, name, groups, 128);
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

fn voice(h: &Harness, id: AudioEventId) -> &acacia_audio_mixer::mixer::state::ActiveVoice {
    let voice = h.events.instance(id).unwrap().voices[0].id;
    h.engine.active_voices.get(&voice).unwrap()
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.002, "{actual} != {expected}");
}

#[test]
fn age_ducking_compounds_then_recovers_with_independent_sample_ramps() {
    let mut h = Harness::new(64);
    h.clip("tone", 48_000);
    configure(&mut h, "shared", AudioDuckingMode::Age, true);
    let a = begin(&mut h, "a", &["shared"]);
    h.render(8);
    let b = begin(&mut h, "b", &["shared"]);
    let c = begin(&mut h, "c", &["shared"]);
    let output = h.render(240);
    close(
        *output.last().unwrap(),
        0.5 * std::f32::consts::FRAC_1_SQRT_2 * (0.625 + 0.75 + 1.0),
    );
    close(voice(&h, a).ducking_fade.current, 0.625);
    close(voice(&h, b).ducking_fade.current, 0.75);
    close(voice(&h, c).ducking_fade.current, 1.0);
    h.events.set_volume(a, 0.0).unwrap();
    h.tick();
    h.render(240);
    close(voice(&h, a).ducking_fade.current, 0.25);
    close(voice(&h, a).volume_fade.current, 0.0);
    h.events.set_volume(a, 0.8).unwrap();
    h.events.stop(c, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(480);
    close(voice(&h, a).ducking_fade.current, 0.375);
    close(voice(&h, b).ducking_fade.current, 0.75);
    close(voice(&h, a).volume_fade.current, 0.8);
    h.render(480);
    close(voice(&h, a).ducking_fade.current, 0.5);
    close(voice(&h, b).ducking_fade.current, 1.0);
    assert_eq!(h.events.instance(a).unwrap().volume(), 0.8);
}

#[test]
fn no_recovery_keeps_the_lowest_scale_until_the_event_restarts() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    configure(&mut h, "shared", AudioDuckingMode::Age, false);
    let a = begin(&mut h, "a", &["shared"]);
    let b = begin(&mut h, "b", &["shared"]);
    h.render(480);
    close(voice(&h, a).ducking_fade.current, 0.5);
    h.events.stop(b, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(960);
    close(voice(&h, a).ducking_fade.current, 0.5);
    h.events.stop(a, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.events.start(a, Quantization::Immediate).unwrap();
    h.tick();
    h.render(8);
    close(voice(&h, a).ducking_fade.current, 1.0);
}

#[test]
fn priority_ranking_and_multiple_groups_multiply_without_changing_user_volume() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    configure(&mut h, "age", AudioDuckingMode::Age, true);
    configure(&mut h, "priority", AudioDuckingMode::Priority, true);
    let high = create(&mut h, "high", &["age", "priority"], 200);
    h.events.start(high, Quantization::Immediate).unwrap();
    let low = create(&mut h, "low", &["age", "priority"], 100);
    h.events.start(low, Quantization::Immediate).unwrap();
    let newest = create(&mut h, "newest", &["age", "priority"], 150);
    h.events.start(newest, Quantization::Immediate).unwrap();
    h.tick();
    h.render(480);
    close(voice(&h, high).ducking_fade.current, 0.25);
    close(voice(&h, low).ducking_fade.current, 0.125);
    close(voice(&h, newest).ducking_fade.current, 0.5);
    for id in [high, low, newest] {
        assert_eq!(h.events.instance(id).unwrap().volume(), 1.0);
    }
}

#[test]
#[cfg(feature = "dimension-3d")]
fn distance_ranking_updates_when_sources_move() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    configure(&mut h, "shared", AudioDuckingMode::Distance, true);
    let near = create(&mut h, "near", &["shared"], 128);
    let far = create(&mut h, "far", &["shared"], 128);
    h.events
        .set_placement(near, AudioPlacement::At3D(Vector3::UNIT_X))
        .unwrap();
    h.events
        .set_placement(far, AudioPlacement::At3D((glam::Vec3::X * 2.0).to_script()))
        .unwrap();
    h.events.start(near, Quantization::Immediate).unwrap();
    h.events.start(far, Quantization::Immediate).unwrap();
    h.tick();
    h.render(480);
    close(voice(&h, near).ducking_fade.current, 1.0);
    close(voice(&h, far).ducking_fade.current, 0.5);
    h.events
        .set_placement(near, AudioPlacement::At3D((glam::Vec3::X * 3.0).to_script()))
        .unwrap();
    h.tick();
    h.render(960);
    close(voice(&h, near).ducking_fade.current, 0.5);
    close(voice(&h, far).ducking_fade.current, 1.0);
}

#[test]
fn failed_admission_never_ducks_existing_members() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                ducking: AudioConcurrencyDucking {
                    volume_scale: 0.0,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    let a = begin(&mut h, "a", &["shared"]);
    let b = create(&mut h, "b", &["shared"], 128);
    assert!(h.events.start(b, Quantization::Immediate).is_err());
    h.tick();
    h.render(480);
    close(voice(&h, a).ducking_fade.current, 1.0);
}

#[test]
fn scheduled_and_paused_voices_use_the_current_clock_gain_on_the_first_audible_frame() {
    for scheduled in [true, false] {
        let mut h = Harness::new(32);
        h.clip("tone", 48_000);
        configure(&mut h, "shared", AudioDuckingMode::Age, true);
        h.engine.advance_clock(1);
        let a = create(&mut h, "a", &["shared"], 128);
        h.events
            .start(
                a,
                if scheduled {
                    Quantization::NextBeat
                } else {
                    Quantization::Immediate
                },
            )
            .unwrap();
        if !scheduled {
            h.events.pause(a).unwrap();
        }
        let b = create(&mut h, "b", &["shared"], 128);
        h.events.set_volume(b, 0.0).unwrap();
        h.events.start(b, Quantization::Immediate).unwrap();
        h.tick();
        let output = if scheduled {
            h.render(24_000)
        } else {
            assert!(h.render(24_000).iter().all(|sample| *sample == 0.0));
            h.events.resume(a).unwrap();
            h.tick();
            h.render(1)
        };
        close(*output.last().unwrap(), 0.25 * std::f32::consts::FRAC_1_SQRT_2);
        close(voice(&h, a).ducking_fade.current, 0.5);
    }
}

#[test]
fn late_ducking_commands_catch_up_instead_of_restarting_the_fade() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    configure(&mut h, "shared", AudioDuckingMode::Age, true);
    let a = begin(&mut h, "a", &["shared"]);
    h.render(8);
    let b = create(&mut h, "b", &["shared"], 128);
    h.events.set_volume(b, 0.0).unwrap();
    h.events.start(b, Quantization::Immediate).unwrap();
    h.tick();
    h.engine.advance_clock(480);
    let output = h.render(1);
    close(output[0], 0.25 * std::f32::consts::FRAC_1_SQRT_2);
    close(voice(&h, a).ducking_fade.current, 0.5);
    h.tick();
    h.render(8);
    assert_eq!(h.events.instance(b).unwrap().voices.len(), 1);
}

#[test]
fn dsp_clock_pause_freezes_ducking_and_owner_scopes_stay_independent() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    configure(&mut h, "shared", AudioDuckingMode::Age, true);
    let mut options = h.audio.get_concurrency("shared").unwrap();
    options.limit_to_owner = true;
    h.audio.configure_concurrency("shared", options).unwrap();
    let a = begin(&mut h, "a", &["shared"]);
    h.render(8);
    let other = create(&mut h, "other", &["shared"], 128);
    h.events
        .set_concurrency_owner(other, acacia_audio_core::engine::owner_from_code(42))
        .unwrap();
    h.events.start(other, Quantization::Immediate).unwrap();
    h.tick();
    h.render(480);
    close(voice(&h, a).ducking_fade.current, 1.0);
    let _b = begin(&mut h, "b", &["shared"]);
    h.audio.set_paused(true).unwrap();
    h.render(480);
    close(voice(&h, a).ducking_fade.current, 1.0);
    h.audio.set_paused(false).unwrap();
    h.render(240);
    close(voice(&h, a).ducking_fade.current, 0.75);
    close(voice(&h, other).ducking_fade.current, 1.0);
}

#[test]
fn nested_ducking_controls_the_child_without_overwriting_parent_or_child_volume() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    configure(&mut h, "shared", AudioDuckingMode::Age, true);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_audio_event_model::AudioEvent::from(definition(Instrument::Single { clip: "tone".into() })),
    );
    h.definitions.insert("child".into(), handle);
    let mut parent = definition(Instrument::Nested {
        inherit_bus: false,
        inherit_parameters: false,
        event: "child".into(),
        parameters: Default::default(),
    });
    parent.name = "parent".into();
    parent.concurrency = vec!["shared".into()];
    let parent = h.events.create(Arc::new(parent)).unwrap();
    h.events.set_volume(parent, 0.5).unwrap();
    h.events.start(parent, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(parent).unwrap().unwrap();
    h.events.set_volume(child, 0.5).unwrap();
    h.tick();
    h.render(8);
    let other = create(&mut h, "other", &["shared"], 128);
    h.events.set_volume(other, 0.0).unwrap();
    h.events.start(other, Quantization::Immediate).unwrap();
    h.tick();
    let output = h.render(480);
    close(*output.last().unwrap(), 0.0625 * std::f32::consts::FRAC_1_SQRT_2);
    close(voice(&h, child).ducking_fade.current, 0.5);
    assert_eq!(h.events.instance(parent).unwrap().volume(), 0.5);
    assert_eq!(h.events.instance(child).unwrap().volume(), 0.5);
}

#[test]
fn quietest_stealing_uses_gain_before_ducking_to_avoid_feedback() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                max_count: 2,
                rule: AudioConcurrencyRule::StopQuietest,
                ducking: AudioConcurrencyDucking {
                    volume_scale: 0.1,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    let a = begin(&mut h, "a", &["shared"]);
    let b = begin(&mut h, "b", &["shared"]);
    h.events.set_volume(b, 0.5).unwrap();
    h.tick();
    h.render(480);
    close(voice(&h, a).ducking_fade.current, 0.1);
    let _c = begin(&mut h, "c", &["shared"]);
    assert_eq!(h.events.state(a), EventState::Playing);
    assert_eq!(h.events.state(b), EventState::Stopping);
}

#[test]
fn seeking_during_a_duck_preserves_the_clocked_gain_on_replacement_voices() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    configure(&mut h, "shared", AudioDuckingMode::Age, true);
    let a = begin(&mut h, "a", &["shared"]);
    h.render(8);
    let b = create(&mut h, "b", &["shared"], 128);
    h.events.set_volume(b, 0.0).unwrap();
    h.events.start(b, Quantization::Immediate).unwrap();
    h.tick();
    h.render(240);
    close(voice(&h, a).ducking_fade.current, 0.75);
    let original = voice(&h, a).id;
    h.events.set_timeline_position(a, 0.1).unwrap();
    h.tick();
    h.render(192);
    assert_ne!(voice(&h, a).id, original);
    close(voice(&h, a).ducking_fade.current, 0.55);
    let output = h.render(48);
    close(*output.last().unwrap(), 0.25 * std::f32::consts::FRAC_1_SQRT_2);
}
