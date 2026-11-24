#![cfg(feature = "audio")]
#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_audio::{AudioClip, AudioCommand, AudioConfig, AudioState, Fade, PlayOptions, VoiceId};
use acacia_ecs::World;
use acacia_tween::{
    TweenBindings, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenPreview,
    TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};
use outcomes::reported_outcome;

fn install(world: &mut World) -> (VoiceId, crossbeam_channel::Receiver<AudioCommand>) {
    let (tx, rx) = crossbeam_channel::bounded(4096);
    let mut state = AudioState::new(tx, &AudioConfig::default());
    let clip = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = state.play(&clip, &PlayOptions::default()).unwrap();
    world.insert_resource(state);
    (voice, rx)
}
fn clip(voice: VoiceId, to: f32) -> TweenClip {
    TweenClip::to(TweenTarget::audio_volume(voice), to, 1., Default::default()).unwrap()
}
fn volume(world: &World, voice: VoiceId) -> f32 {
    world
        .get_resource::<AudioState>()
        .unwrap()
        .voice_volume(voice)
        .unwrap()
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}

#[test]
fn audio_easing_overshoot_stays_alive_and_returns_to_the_endpoint() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let settings = TweenSettings {
        ease: acacia_tween::TweenEase::out_back(2.).unwrap(),
        ..Default::default()
    };
    let volume_handle = clip(voice, 0.)
        .with(settings.clone())
        .unwrap()
        .play(&mut world)
        .unwrap();
    let pitch = TweenClip::to(TweenTarget::audio_pitch(voice), 0.01, 1., settings)
        .unwrap()
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.5);
    assert!(volume_handle.is_active(&world) && pitch.is_active(&world));
    assert_eq!(volume(&world, voice), 0.);
    assert_eq!(
        world
            .get_resource::<AudioState>()
            .unwrap()
            .voice_playback_rate(voice),
        Some(1. / 16.)
    );
    tick(&mut world, 0.5);
    for handle in [volume_handle, pitch] {
        assert_eq!(
            reported_outcome(&mut world, &handle),
            TweenOutcome::Completed
        );
    }
}

#[test]
fn audio_sequence_captures_each_start_at_activation_and_delays_pitch() {
    for small in [false, true] {
        let mut world = World::new();
        let (voice, _rx) = install(&mut world);
        let sequence = clip(voice, 0.).append(clip(voice, 1.)).unwrap();
        let handle = sequence.play(&mut world).unwrap();
        let pitch = TweenClip::to(
            TweenTarget::audio_pitch(voice),
            2.,
            1.,
            TweenSettings {
                delay: 1.,
                ..Default::default()
            },
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        if small {
            for _ in 0..3 {
                tick(&mut world, 0.5);
            }
        } else {
            tick(&mut world, 1.5);
        }
        assert_eq!(volume(&world, voice), 0.5);
        assert_eq!(
            world
                .get_resource::<AudioState>()
                .unwrap()
                .voice_playback_rate(voice),
            Some(1.5)
        );
        assert!(handle.is_active(&world) && pitch.is_active(&world));
        tick(&mut world, 0.5);
        assert_eq!(volume(&world, voice), 1.);
        assert!(!handle.is_active(&world) && !pitch.is_active(&world));
    }
}

#[test]
fn stopped_voices_retire_active_paused_and_delayed_tweens_and_forced_completion() {
    for mode in 0..3 {
        for complete in [false, true] {
            let mut world = World::new();
            let (voice, _rx) = install(&mut world);
            let mut settings = TweenSettings::default();
            if mode == 2 {
                settings.delay = 100.;
            }
            let handle = clip(voice, 0.)
                .with(settings)
                .unwrap()
                .play(&mut world)
                .unwrap();
            if mode == 1 {
                handle.pause(&mut world).unwrap();
            }
            world
                .get_resource_mut::<AudioState>()
                .unwrap()
                .stop(voice, Fade::NONE)
                .unwrap();
            if complete {
                handle.complete(&mut world).unwrap();
            } else {
                tick(&mut world, 0.1);
            }
            assert_eq!(
                reported_outcome(&mut world, &handle),
                TweenOutcome::TargetDestroyed
            );
            assert_eq!(volume(&world, voice), 1.);
        }
    }
}

#[test]
fn replacement_of_the_audio_state_cannot_redirect_a_retained_voice_binding() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let handle = clip(voice, 0.).play(&mut world).unwrap();
    tick(&mut world, 0.25);
    let (next, _next_rx) = install(&mut world);
    assert_eq!(voice, next);
    tick(&mut world, 0.25);
    assert_eq!(
        reported_outcome(&mut world, &handle),
        TweenOutcome::TargetDestroyed
    );
    assert_eq!(volume(&world, next), 1.);
}

#[test]
fn audio_ownership_is_per_voice_and_property() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let old = clip(voice, 0.).play(&mut world).unwrap();
    let pitch = TweenClip::to(TweenTarget::audio_pitch(voice), 2., 1., Default::default())
        .unwrap()
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.25);
    let next = clip(voice, 0.25).play(&mut world).unwrap();
    runtime::kill_all(&mut world, acacia_core::Entity::PLACEHOLDER);
    assert!(old.is_active(&world) && next.is_active(&world) && pitch.is_active(&world));
    tick(&mut world, 0.5);
    assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::Replaced);
    assert_eq!(volume(&world, voice), 0.5);
    assert!(next.is_active(&world) && pitch.is_active(&world));
}

#[test]
fn symbolic_audio_clips_replay_and_preview_restores_both_properties() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let named = TweenClip::to(
        TweenTarget::<f32>::named("volume").unwrap(),
        0.,
        1.,
        Default::default(),
    )
    .unwrap();
    let named = TweenClip::deserialize(&named.serialize().unwrap()).unwrap();
    let mut bindings = TweenBindings::new();
    bindings
        .bind_target("volume", TweenTarget::audio_volume(voice))
        .unwrap();
    let graph = named
        .join(TweenClip::to(TweenTarget::audio_pitch(voice), 2., 1., Default::default()).unwrap())
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &graph, &bindings).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(volume(preview.world(), voice), 0.5);
        assert_eq!(
            preview
                .world()
                .get_resource::<AudioState>()
                .unwrap()
                .voice_playback_rate(voice),
            Some(1.5)
        );
    }
    assert_eq!(volume(&world, voice), 1.);
    assert_eq!(
        world
            .get_resource::<AudioState>()
            .unwrap()
            .voice_playback_rate(voice),
        Some(1.)
    );
    for _ in 0..2 {
        graph.play_with(&mut world, &bindings).unwrap();
        tick(&mut world, 1.);
    }
    assert_eq!(volume(&world, voice), 0.);
}

#[test]
fn missing_audio_state_and_stopped_voices_are_rejected_without_reservations() {
    let mut world = World::new();
    assert!(matches!(
        clip(VoiceId(0), 0.).play(&mut world),
        Err(TweenError::MissingBinding)
    ));
    let (voice, _rx) = install(&mut world);
    world
        .get_resource_mut::<AudioState>()
        .unwrap()
        .stop(voice, Fade::NONE)
        .unwrap();
    assert!(matches!(
        clip(voice, 0.).play(&mut world),
        Err(TweenError::MissingBinding)
    ));
    assert_eq!(runtime::active_count(&world), 0);
}

#[cfg(feature = "ffi")]
#[test]
fn raw_bridge_rejects_incompatible_adapter_types_values_and_ambiguous_descriptors() {
    use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
    use acacia_tween::ffi::{acacia_tween_clip_play, acacia_tween_last_error};
    use serde_json::json;
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let named = TweenClip::to(
        TweenTarget::<f32>::named("voice").unwrap(),
        0.,
        1.,
        Default::default(),
    )
    .unwrap();
    let base: serde_json::Value = serde_json::from_slice(&named.serialize().unwrap()).unwrap();
    for (case, expected) in [
        (0, TweenError::TypeMismatch),
        (1, TweenError::InvalidValue),
        (2, TweenError::InvalidValue),
        (3, TweenError::InvalidComposition),
        (4, TweenError::MissingBinding),
    ] {
        let mut data = base.clone();
        let node = &mut data["nodes"][0];
        node["target"] = json!({"adapter":{"kind":"audio_volume","voice":voice.0}});
        match case {
            0 => node["value_kind"] = json!(1),
            1 => node["to"] = json!([-1., 0., 0., 0.]),
            2 => node["target"]["entity"] = json!(1_u64 << 32),
            3 => node["target"]["name"] = json!("ambiguous"),
            _ => node["target"]["adapter"]["voice"] = json!(u32::MAX),
        }
        let bytes = serde_json::to_vec(&data).unwrap();
        let mut id = acacia_tween::ffi::TweenIdFfi::default();
        let (status, error) = enter_world(&mut world, |_scope| {
            // SAFETY: the byte buffer and output storage remain valid for this call.
            let status = unsafe {
                acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id))
            };
            (status, acacia_tween_last_error())
        })
        .unwrap();
        assert_ne!(status, StatusCode::Ok);
        assert_eq!(error, expected as u8);
        assert_eq!(id, acacia_tween::ffi::TweenIdFfi::default());
        assert_eq!(runtime::active_count(&world), 0);
    }
}
