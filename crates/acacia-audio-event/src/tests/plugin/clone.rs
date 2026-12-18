use acacia_audio_core::AudioVoiceId;
use acacia_audio_mixer::components::{AudioSource2D, AudioSource3D, AudioSourceSettings};
use acacia_core::Entity;

use super::*;

fn playing(voices: &[u32]) -> AudioSourceSettings {
    AudioSourceSettings {
        instances: voices.iter().copied().map(AudioVoiceId).collect(),
        volume: 0.4,
        ..Default::default()
    }
}

fn audio_app() -> App {
    let mut app = App::new();
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    app.world.register_component::<AudioSource2D>("AudioSource2D");
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn clone(app: &mut App, source: Entity) -> Entity {
    app.world
        .clone_entity_recursive(source, None)
        .expect("the source is alive")
}

#[test]
fn a_cloned_3d_audio_source_starts_without_the_original_voices() {
    let mut app = audio_app();
    let source = app.world.spawn();
    app.world.add_component(
        source,
        AudioSource3D {
            settings: playing(&[3, 9]),
        },
    );

    let copy = clone(&mut app, source);

    let copied = app.world.get_component::<AudioSource3D>(copy).unwrap();
    assert!(copied.instances.is_empty());
    assert_eq!(copied.volume, 0.4);
    drop(copied);
    let original = app.world.get_component::<AudioSource3D>(source).unwrap();
    assert_eq!(original.instances, [AudioVoiceId(3), AudioVoiceId(9)]);
}

#[test]
fn a_cloned_2d_audio_source_starts_without_the_original_voices() {
    let mut app = audio_app();
    let source = app.world.spawn();
    app.world.add_component(
        source,
        AudioSource2D {
            settings: playing(&[4]),
        },
    );

    let copy = clone(&mut app, source);

    let copied = app.world.get_component::<AudioSource2D>(copy).unwrap();
    assert!(copied.instances.is_empty());
    assert_eq!(copied.volume, 0.4);
    drop(copied);
    let original = app.world.get_component::<AudioSource2D>(source).unwrap();
    assert_eq!(original.instances, [AudioVoiceId(4)]);
}
