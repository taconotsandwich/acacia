use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenPreview, TweenTarget};
use acacia_tweening_editor::tween_preview::bindings::resolve_bindings;
use acacia_tweening_editor::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};

fn binding(name: &str, target: TweenPreviewTarget) -> TweenPreviewBinding {
    TweenPreviewBinding {
        name: name.into(),
        node_id: "node".into(),
        target,
    }
}
fn scalar(name: &str, end: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::named(name).unwrap(),
        end,
        1.,
        Default::default(),
    )
    .unwrap()
}

#[test]
fn audio_preview_resolves_one_live_source_voice_and_rejects_ambiguity() {
    crate::initialize_editor_registry();
    use acacia_audio::state::track_source;
    use acacia_audio::{
        AudioClip, AudioConfig, AudioSourceDomain, AudioSourceKey, AudioState, PlayOptions,
    };
    let mut world = World::new();
    let node = world.spawn();
    let (tx, _rx) = crossbeam_channel::bounded(4096);
    let mut audio = AudioState::new(tx, &AudioConfig::default());
    let source = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = audio.play(&source, &PlayOptions::default()).unwrap();
    let key = AudioSourceKey {
        entity: node,
        domain: AudioSourceDomain::Source3D,
    };
    track_source(&mut audio, key, vec![voice]);
    world.insert_resource(audio);
    let descriptions = [
        binding("volume", TweenPreviewTarget::AudioVolume),
        binding("pitch", TweenPreviewTarget::AudioPitch),
    ];
    let bindings = resolve_bindings(&world, &descriptions, |_| Some(node)).unwrap();
    let clip = scalar("volume", 0.).join(scalar("pitch", 2.)).unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &bindings).unwrap();
        preview.seek(0.5).unwrap();
        let audio = preview.world().get_resource::<AudioState>().unwrap();
        assert_eq!(audio.voice_volume(voice), Some(0.5));
        assert_eq!(audio.voice_playback_rate(voice), Some(1.5));
    }
    let audio = world.get_resource_mut::<AudioState>().unwrap();
    assert_eq!(audio.voice_volume(voice), Some(1.));
    assert_eq!(audio.voice_playback_rate(voice), Some(1.));
    let other = audio.play(&source, &PlayOptions::default()).unwrap();
    track_source(audio, key, vec![other]);
    assert!(resolve_bindings(&world, &descriptions, |_| Some(node)).is_err());
}
