use acacia_audio_device::{Audio, AudioState};
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Vector2};
use acacia_ecs::WorldTransform3D;
use acacia_loader::Handle;
use acacia_node::NodeComponentRegistry;
use glam::Quat;

use super::*;
use acacia_audio_device::{AudioSourceDomain, AudioSourceKey};
use acacia_audio_mixer::components::{AudioSource3D, AudioSourceSettings};
use acacia_audio_spatial::{
    schema::MultiPositionEmitter, schema::MultiPositionMode, spatial::attenuation::AudioAttenuationMode,
};

const LEFT: Vec3 = Vec3::new(-3.0, 0.0, 0.0);
const RIGHT: Vec3 = Vec3::new(3.0, 0.0, 0.0);

fn settings() -> AudioSourceSettings {
    let sound = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&sound));
    assert!(acacia_loader::engine::handle_set_loaded(&sound, constant_clip(0.5)));
    AudioSourceSettings {
        sound: Some(sound),
        play_on_start: true,
        looping: true,
        min_distance: 1.0,
        max_distance: 1_000.0,
        attenuation_model: AudioAttenuationMode::Inverse,
        ..Default::default()
    }
}

fn source_at(app: &mut App, position: Vec3, rotation: Quat) -> Entity {
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let settings = settings();
    let entity = spawn(app, AudioSource3D::from(settings));
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rotation.to_script())
            .to_world(),
    );
    entity
}

fn emitter(positions: &[Vec3], mode: MultiPositionMode) -> MultiPositionEmitter {
    MultiPositionEmitter::new(positions.to_vec(), mode).unwrap()
}

fn voice_of(app: &App, entity: Entity, domain: AudioSourceDomain) -> AudioVoiceId {
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let voices = audio
        .tracked_audio_sources
        .get(&AudioSourceKey { entity, domain })
        .unwrap();
    voices[0]
}

/// Where the voice sounds from for listener slot 0, if not from its own place.
fn offset(app: &App, voice: AudioVoiceId) -> Option<Vec3> {
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    audio.voice_paths(voice).0[0].map(|path| path.offset)
}

fn taps(app: &App, voice: AudioVoiceId) -> usize {
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    audio.voice_reflections(voice).len()
}

fn near(actual: Vec3, expected: Vec3) {
    assert!(actual.distance(expected) < 1e-4, "{actual} != {expected}");
}

#[test]
fn a_component_moves_the_voice_with_its_entity() {
    let mut app = offline_app();
    set_listener(&app, Vec3::new(10.0, 0.0, 1.0));
    let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let at = Vec3::new(10.0, 0.0, 0.0);
    let entity = source_at(&mut app, at, turn);
    app.world
        .add_component(entity, emitter(&[LEFT, RIGHT], MultiPositionMode::SingleSource));
    app.run_once();
    let voice = voice_of(&app, entity, AudioSourceDomain::Source3D);
    // A quarter turn about Y sends +X to -Z, so the left position is at +Z,
    // on the listener's side of the entity.
    near(offset(&app, voice).unwrap(), turn * LEFT);
    assert_eq!(taps(&app, voice), 0);

    set_listener(&app, Vec3::new(10.0, 0.0, -1.0));
    app.run_once();
    near(offset(&app, voice).unwrap(), turn * RIGHT);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_two_dimensional_source_turns_its_positions_in_the_plane() {
    use acacia_ecs::WorldTransform2D;

    use acacia_audio_mixer::components::AudioSource2D;

    let mut app = offline_app();
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    set_listener(&app, Vec3::new(5.0, 2.0, 0.0));
    let settings = settings();
    let entity = spawn(&mut app, AudioSource2D::from(settings));
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(5.0, 0.0))
            .with_local_rotation(std::f32::consts::FRAC_PI_2)
            .to_world(),
    );
    app.world
        .add_component(entity, emitter(&[LEFT, RIGHT], MultiPositionMode::SingleSource));
    app.run_once();
    let voice = voice_of(&app, entity, AudioSourceDomain::Source2D);
    // A quarter turn sends +X to +Y, so the right position faces the listener.
    near(offset(&app, voice).unwrap(), Vec3::new(0.0, 3.0, 0.0));
}

#[test]
fn a_multi_source_component_sounds_like_a_source_at_every_position() {
    let listener = Vec3::new(0.5, 0.0, 1.0);

    let mut emitted = offline_app();
    set_listener(&emitted, listener);
    let entity = source_at(&mut emitted, Vec3::ZERO, Quat::IDENTITY);
    emitted
        .world
        .add_component(entity, emitter(&[LEFT, RIGHT], MultiPositionMode::MultiSource));
    let level_of_one = level(&mut emitted);
    let voice = voice_of(&emitted, entity, AudioSourceDomain::Source3D);
    assert_eq!(taps(&emitted, voice), 1);

    let mut plain = offline_app();
    set_listener(&plain, listener);
    source_at(&mut plain, LEFT, Quat::IDENTITY);
    source_at(&mut plain, RIGHT, Quat::IDENTITY);
    close(level_of_one, level(&mut plain));
}

#[test]
fn a_voice_without_its_component_goes_back_to_its_own_place() {
    let mut app = offline_app();
    set_listener(&app, Vec3::new(1.0, 0.0, 0.0));
    let entity = source_at(&mut app, Vec3::ZERO, Quat::IDENTITY);
    app.world
        .add_component(entity, emitter(&[LEFT, RIGHT], MultiPositionMode::MultiSource));
    app.run_once();
    let voice = voice_of(&app, entity, AudioSourceDomain::Source3D);
    near(offset(&app, voice).unwrap(), RIGHT);
    assert_eq!(taps(&app, voice), 1);

    assert!(app.world.set_component_enabled::<MultiPositionEmitter>(entity, false));
    app.run_once();
    assert_eq!(offset(&app, voice), None);
    assert_eq!(taps(&app, voice), 0);

    app.world.set_component_enabled::<MultiPositionEmitter>(entity, true);
    app.run_once();
    near(offset(&app, voice).unwrap(), RIGHT);
    assert_eq!(taps(&app, voice), 1);

    app.world.remove_component::<MultiPositionEmitter>(entity);
    app.run_once();
    assert_eq!(offset(&app, voice), None);
    assert_eq!(taps(&app, voice), 0);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert!(audio.room_issues().is_empty());
}

#[test]
fn an_invalid_component_is_reported_and_the_voice_stays_where_it_is() {
    let mut app = offline_app();
    let entity = source_at(&mut app, Vec3::ZERO, Quat::IDENTITY);
    let added_in_a_scene: MultiPositionEmitter = serde_json::from_str(r#"{"positions":[]}"#).unwrap();
    app.world.add_component(entity, added_in_a_scene);
    app.run_once();
    let voice = voice_of(&app, entity, AudioSourceDomain::Source3D);
    assert_eq!(offset(&app, voice), None);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let issues = audio.room_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].contains("multi-position emitter"), "{issues:?}");
}

#[test]
fn the_plugin_registers_the_descriptor() {
    let app = offline_app();
    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("MultiPositionEmitter").is_some());
}
