//! Spatial audio the way Wwise Spatial Audio builds a house: two rooms joined
//! by a portal, and a wall material that lets a sound through once the door
//! shuts.

use acacia_app::App;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Entity};
use acacia_ecs::WorldTransform3D;
use acacia_loader::{AssetLoaderPlugin, Handle};
use acacia_zone::{Zone3D, ZoneShape3D};
use glam::Vec3;

use crate::AudioPlugin;
use acacia_audio_core::{AudioClip, AudioVoiceId};
use acacia_audio_device::{Audio, AudioBankAsset, AudioState};
use acacia_audio_mixer::{
    config::AudioMixerSettings, state::options::AudioPlacement, state::options::AudioPlayOptions,
};
use acacia_audio_spatial::spatial::occlusion::OcclusionFilter;
use acacia_audio_spatial::spatial::paths::VoicePath;
use acacia_audio_spatial::{
    schema::AudioPortal, schema::AudioRoom, schema::AudioSurfaceMaterialDefinition, spatial::listeners::AudioListener,
    spatial::occlusion::AudioOcclusion,
};

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(10.0, 0.0, 0.0);
const RADIO_FRAMES: usize = 480_000;
const BRICK: AudioOcclusion = AudioOcclusion {
    occlusion: 0.75,
    obstruction: 0.5,
};

fn house() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 256,
        ..AudioMixerSettings::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn spawn_with_sphere<T: acacia_ecs::Component>(app: &mut App, component: T, center: Vec3, radius: f32) -> Entity {
    app.world.register_component::<Zone3D>("Zone3D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = app.world.spawn();
    app.world.add_component(entity, component);
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(center.to_script())
            .to_world(),
    );
    app.world.add_component(
        entity,
        Zone3D::default().with_shape(ZoneShape3D::sphere(radius)).unwrap(),
    );
    entity
}

fn room(name: &str, wall: Option<String>) -> AudioRoom {
    AudioRoom::default()
        .with_name(name)
        .unwrap()
        .with_room_tone(None)
        .unwrap()
        .with_room_tone_volume(1.0)
        .unwrap()
        .with_wall_material(wall)
        .unwrap()
}

/// The portal on the straight line between the hall and the kitchen.
fn door() -> AudioPortal {
    AudioPortal::default()
        .with_name("Door")
        .unwrap()
        .with_front_room(Some("Hall".into()))
        .unwrap()
        .with_back_room(Some("Kitchen".into()))
        .unwrap()
        .with_openness(1.0)
        .unwrap()
}

/// A brick material in a bank of its own, as the reference a room names.
fn brick_in_a_bank(app: &App) -> String {
    let banks = AudioState::of(&app.world.resource::<Audio>()).banks().clone();
    let bank = banks.create("walls").unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_audio_spatial::schema::AudioSurfaceMaterial::from(AudioSurfaceMaterialDefinition {
            name: "Brick".into(),
            transmission: BRICK,
            absorption: [0.0; 3],
        }),
    );
    banks
        .insert(bank, "brick", AudioBankAsset::try_from(&handle).unwrap())
        .unwrap();
    banks.asset_reference(bank, "brick").unwrap()
}

/// The gain the transmission filter of `params` gives a constant signal.
fn through(params: AudioOcclusion) -> f32 {
    let mut filter = OcclusionFilter::default();
    filter.configure(params, 48_000);
    filter.recorded().gain
}

fn radio_at(app: &mut App, position: Vec3) -> AudioVoiceId {
    let clip = AudioClip::buffered(
        vec![0.5; RADIO_FRAMES].into(),
        48_000,
        1,
        RADIO_FRAMES as u64,
        RADIO_FRAMES as f64 / 48_000.0,
    );
    let options = AudioPlayOptions {
        looping: true,
        placement: Some(AudioPlacement::At3D(position.to_script())),
        ..Default::default()
    };
    let mut audio = app.world.resource_mut::<Audio>();
    let audio = AudioState::of_mut(&mut audio);
    audio.play(&clip, &options).unwrap()
}

fn listen_at(app: &App, position: Vec3) {
    let listener = AudioListener {
        position: position.to_script(),
        ..Default::default()
    };
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    audio.set_listener(0, Some(listener)).unwrap();
}

/// Run a frame and measure the settled second half of a tenth of a second.
fn heard(app: &mut App) -> f32 {
    app.run_once();
    let samples = AudioState::of(&app.world.resource::<Audio>()).render(4_800).unwrap();
    let settled = &samples[samples.len() / 2..];
    let energy: f32 = settled.iter().map(|sample| sample * sample).sum();
    (energy / settled.len() as f32).sqrt()
}

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= expected.abs() * 0.01 + 1e-6,
        "{actual} != {expected}"
    );
}

fn route(app: &App, voice: AudioVoiceId) -> VoicePath {
    let paths = AudioState::of(&app.world.resource::<Audio>()).voice_paths(voice);
    paths.0[0].expect("a route between two rooms")
}

fn set_openness(app: &mut App, portal: Entity, openness: f32) {
    let mut door = app.world.get_component_mut::<AudioPortal>(portal).unwrap();
    door.set_openness(openness).unwrap();
}

#[test]
fn a_shut_door_leaves_the_radio_heard_through_the_brick_wall_and_opening_it_restores_the_route() {
    let mut app = house();
    let radio = radio_at(&mut app, Vec3::new(2.0, 0.0, 0.0));
    listen_at(&app, Vec3::new(8.0, 0.0, 0.0));
    let direct = heard(&mut app);
    assert!(direct > 0.001, "{direct}");

    // The hall's walls are brick from a bank, and the open door is on the
    // straight line, so the radio sounds as if there were no rooms at all.
    let brick = brick_in_a_bank(&app);
    spawn_with_sphere(&mut app, room("Hall", Some(brick)), HALL, 4.0);
    spawn_with_sphere(&mut app, room("Kitchen", None), KITCHEN, 4.0);
    let portal = spawn_with_sphere(&mut app, door(), Vec3::new(5.0, 0.0, 0.0), 1.0);
    close(heard(&mut app), direct);
    let open = route(&app, radio);
    assert_eq!((open.gain, open.occlusion), (1.0, AudioOcclusion::default()));

    // Shut, the door gives no route, and the radio is heard through the wall
    // with the brick's transmission loss rather than not at all.
    set_openness(&mut app, portal, 0.0);
    let walled = heard(&mut app);
    close(walled, direct * through(BRICK));
    assert!(walled > 0.0 && walled < direct * 0.99, "{walled}");
    let shut = route(&app, radio);
    assert_eq!((shut.gain, shut.occlusion), (1.0, BRICK));

    // Opening it again brings the route through the door back.
    set_openness(&mut app, portal, 1.0);
    close(heard(&mut app), direct);
    assert_eq!(route(&app, radio).occlusion, AudioOcclusion::default());
}
