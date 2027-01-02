use super::outcomes::reported_outcome;
use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::RawId as _;
use acacia_audio::{
    Audio, AudioClip, AudioCommand, AudioFade, AudioMixerSettings, AudioPlayOptions, AudioVoice, AudioVoiceId,
    engine::{AudioState, voice_handle},
};
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_tween::engine::WorldTween;
use acacia_tween::{
    TweenBindings, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenPreview, TweenSettings,
    TweenTarget, TweenUpdatePhase, runtime,
};

fn install(world: &mut World) -> (AudioVoice, crossbeam_channel::Receiver<AudioCommand>) {
    let (tx, rx) = crossbeam_channel::bounded(4096);
    let mut audio = AudioState::new(tx, &AudioMixerSettings::default()).into_audio();
    let clip = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    world.insert_resource(audio);
    (voice, rx)
}
fn clip(voice: AudioVoice, to: f32) -> TweenClip {
    TweenClip::to(TweenTarget::audio_volume(voice), to, 1., Default::default()).unwrap()
}
fn volume(world: &World, voice: AudioVoice) -> f32 {
    AudioState::of(&world.get_resource::<Audio>().unwrap())
        .voice_volume(voice.id())
        .unwrap()
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}

#[test]
fn audio_easing_overshoot_stays_alive_and_returns_to_the_endpoint() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let settings = TweenSettings {
        ease: acacia_tween::Ease::out_back(2.).unwrap(),
        ..Default::default()
    };
    let volume_handle =
        acacia_tween::engine::clip_play(&clip(voice, 0.).with(settings.clone()).unwrap(), &mut world).unwrap();
    let pitch = acacia_tween::engine::clip_play(
        &TweenClip::to(TweenTarget::audio_pitch(voice), 0.01, 1., settings).unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert!(
        acacia_tween::engine::handle_is_active(&volume_handle, &world)
            && acacia_tween::engine::handle_is_active(&pitch, &world)
    );
    assert_eq!(volume(&world, voice), 0.);
    assert_eq!(
        AudioState::of(&world.get_resource::<Audio>().unwrap()).voice_playback_rate(voice.id()),
        Some(1. / 16.)
    );
    tick(&mut world, 0.5);
    for handle in [volume_handle, pitch] {
        assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
    }
}

#[test]
fn audio_sequence_captures_each_start_at_activation_and_delays_pitch() {
    for small in [false, true] {
        let mut world = World::new();
        let (voice, _rx) = install(&mut world);
        let sequence = clip(voice, 0.).append(clip(voice, 1.)).unwrap();
        let handle = acacia_tween::engine::clip_play(&sequence, &mut world).unwrap();
        let pitch = acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::audio_pitch(voice),
                2.,
                1.,
                TweenSettings {
                    delay: 1.,
                    ..Default::default()
                },
            )
            .unwrap(),
            &mut world,
        )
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
            AudioState::of(&world.get_resource::<Audio>().unwrap()).voice_playback_rate(voice.id()),
            Some(1.5)
        );
        assert!(
            acacia_tween::engine::handle_is_active(&handle, &world)
                && acacia_tween::engine::handle_is_active(&pitch, &world)
        );
        tick(&mut world, 0.5);
        assert_eq!(volume(&world, voice), 1.);
        assert!(
            !acacia_tween::engine::handle_is_active(&handle, &world)
                && !acacia_tween::engine::handle_is_active(&pitch, &world)
        );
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
            let handle = acacia_tween::engine::clip_play(&clip(voice, 0.).with(settings).unwrap(), &mut world).unwrap();
            if mode == 1 {
                acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
            }
            AudioState::of_mut(&mut world.get_resource_mut::<Audio>().unwrap())
                .stop(voice.id(), AudioFade::IMMEDIATE)
                .unwrap();
            if complete {
                acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
            } else {
                tick(&mut world, 0.1);
            }
            assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::TargetDestroyed);
            assert_eq!(volume(&world, voice), 1.);
        }
    }
}

#[test]
fn replacement_of_the_audio_state_cannot_redirect_a_retained_voice_binding() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let handle = acacia_tween::engine::clip_play(&clip(voice, 0.), &mut world).unwrap();
    tick(&mut world, 0.25);
    let (next, _next_rx) = install(&mut world);
    assert_eq!(voice, next);
    tick(&mut world, 0.25);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::TargetDestroyed);
    assert_eq!(volume(&world, next), 1.);
}

#[test]
fn audio_ownership_is_per_voice_and_property() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let old = acacia_tween::engine::clip_play(&clip(voice, 0.), &mut world).unwrap();
    let pitch = acacia_tween::engine::clip_play(
        &TweenClip::to(TweenTarget::audio_pitch(voice), 2., 1., Default::default()).unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.25);
    let next = acacia_tween::engine::clip_play(&clip(voice, 0.25), &mut world).unwrap();
    WorldTween::kill_all(&mut world, acacia_core::Entity::PLACEHOLDER);
    assert!(
        acacia_tween::engine::handle_is_active(&old, &world)
            && acacia_tween::engine::handle_is_active(&next, &world)
            && acacia_tween::engine::handle_is_active(&pitch, &world)
    );
    tick(&mut world, 0.5);
    assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::Replaced);
    assert_eq!(volume(&world, voice), 0.5);
    assert!(
        acacia_tween::engine::handle_is_active(&next, &world) && acacia_tween::engine::handle_is_active(&pitch, &world)
    );
}

#[test]
fn symbolic_audio_clips_replay_and_preview_restores_both_properties() {
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let named = TweenClip::to(TweenTarget::<f32>::named("volume").unwrap(), 0., 1., Default::default()).unwrap();
    let named = acacia_tween::engine::clip_deserialize(&acacia_tween::engine::clip_serialize(&named).unwrap()).unwrap();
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
            AudioState::of(&preview.world().get_resource::<Audio>().unwrap()).voice_playback_rate(voice.id()),
            Some(1.5)
        );
    }
    assert_eq!(volume(&world, voice), 1.);
    assert_eq!(
        AudioState::of(&world.get_resource::<Audio>().unwrap()).voice_playback_rate(voice.id()),
        Some(1.)
    );
    for _ in 0..2 {
        acacia_tween::engine::clip_play_with(&graph, &mut world, &bindings).unwrap();
        tick(&mut world, 1.);
    }
    assert_eq!(volume(&world, voice), 0.);
}

#[test]
fn missing_audio_state_and_stopped_voices_are_rejected_without_reservations() {
    let mut world = World::new();
    assert!(matches!(
        acacia_tween::engine::clip_play(&clip(voice_handle(AudioVoiceId::from_raw(0)), 0.), &mut world),
        Err(TweenError::MissingBinding)
    ));
    let (voice, _rx) = install(&mut world);
    AudioState::of_mut(&mut world.get_resource_mut::<Audio>().unwrap())
        .stop(voice.id(), AudioFade::IMMEDIATE)
        .unwrap();
    assert!(matches!(
        acacia_tween::engine::clip_play(&clip(voice, 0.), &mut world),
        Err(TweenError::MissingBinding)
    ));
    assert_eq!(WorldTween::active_count(&world), 0);
}
