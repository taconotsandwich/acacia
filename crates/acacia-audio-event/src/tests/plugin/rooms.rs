use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_spatial::spatial::rooms::{RoomGraph2D, RoomGraph3D};
use acacia_audio_spatial::{
    AudioGeometryDimension, AudioListener2D, AudioListener3D, AudioReverbSend, AudioZoneBindings, MAX_REVERB_BUSES,
    ZoneLayerMask,
    schema::{AudioPortal, AudioRoom},
};
use acacia_core::SettingOverride;
use acacia_ecs::{WorldTransform2D, WorldTransform3D};
use acacia_loader::AssetLoaderPlugin;
use acacia_zone::engine::insert_zone_override;
use acacia_zone::{Zone2D, Zone3D, ZoneGeometry3D, ZoneProfile, ZoneShape2D, ZoneShape3D};
use glam::{Quat, Vec2, Vec3};

use super::*;
use crate::AudioPlugin;
use acacia_audio_core::{AudioBusId, AudioClip, AudioVoiceId};
use acacia_audio_device::AudioBankAsset;
use acacia_audio_event_model::Timeline;
use acacia_audio_event_model::{Instrument, StealingMode};
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioBusConfig, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_audio_spatial::spatial::paths::VoicePaths;

#[path = "emitters.rs"]
mod emitters;
#[path = "reflections.rs"]
mod reflections;
#[path = "spatial_inspection.rs"]
mod spatial_inspection;
#[path = "surfaces.rs"]
mod surfaces;

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(10.0, 0.0, 0.0);
const OUTSIDE: Vec3 = Vec3::new(0.0, 50.0, 0.0);
const CLIP_FRAMES: usize = 480_000;

fn app_with_config(config: AudioMixerSettings) -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 256,
        ..config
    });
    app.add_plugin(AudioPlugin::without_output());
    register_zone_components(&mut app.world);
    app
}

fn offline_app() -> App {
    app_with_config(AudioMixerSettings::default())
}

fn register_zone_components(world: &mut acacia_ecs::World) {
    world.register_component::<Zone2D>("Zone2D");
    world.register_component::<Zone3D>("Zone3D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
}

fn room(name: &str) -> AudioRoom {
    AudioRoom::default()
        .with_name(name)
        .unwrap()
        .with_room_tone(None)
        .unwrap()
        .with_room_tone_volume(1.0)
        .unwrap()
}

fn door(openness: f32) -> AudioPortal {
    AudioPortal::default()
        .with_name("Door")
        .unwrap()
        .with_front_room(Some("Hall".into()))
        .unwrap()
        .with_back_room(Some("Kitchen".into()))
        .unwrap()
        .with_openness(openness)
        .unwrap()
}

fn spawn<T: acacia_ecs::Component>(app: &mut App, component: T) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, component);
    entity
}

fn spawn_room_at(
    app: &mut App,
    component: AudioRoom,
    center: Vec3,
    shape: ZoneShape3D,
    priority: i32,
    profile: Option<Handle<ZoneProfile>>,
) -> Entity {
    let entity = spawn(app, component);
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(center)
            .to_world(),
    );
    app.world.add_component(
        entity,
        Zone3D::default()
            .with_shape(shape)
            .with_priority(priority)
            .with_layers(ZoneLayerMask::ALL.value())
            .with_profile(profile.unwrap_or_else(|| Handle::new(AssetId::NIL))),
    );
    entity
}

fn spawn_room(app: &mut App, component: AudioRoom, center: Vec3) -> Entity {
    spawn_room_at(app, component, center, ZoneShape3D::Sphere { radius: 4.0 }, 0, None)
}

fn spawn_room_2d(
    app: &mut App,
    component: AudioRoom,
    center: Vec2,
    shape: ZoneShape2D,
    priority: i32,
    profile: Option<Handle<ZoneProfile>>,
) -> Entity {
    let entity = spawn(app, component);
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(center)
            .to_world(),
    );
    app.world.add_component(
        entity,
        Zone2D::default()
            .with_shape(shape)
            .with_priority(priority)
            .with_layers(ZoneLayerMask::ALL.value())
            .with_profile(profile.unwrap_or_else(|| Handle::new(AssetId::NIL))),
    );
    entity
}

fn spawn_portal_at(app: &mut App, component: AudioPortal, center: Vec3, shape: ZoneShape3D) -> Entity {
    let entity = spawn(app, component);
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(center)
            .to_world(),
    );
    app.world.add_component(entity, Zone3D::default().with_shape(shape));
    entity
}

fn spawn_door(app: &mut App, openness: f32) -> Entity {
    spawn_portal_at(
        app,
        door(openness),
        Vec3::new(5.0, 0.0, 0.0),
        ZoneShape3D::Sphere { radius: 1.0 },
    )
}

fn loaded<T: acacia_core::Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn reverb_profile(
    world: &acacia_ecs::World,
    bus: &str,
    level: f32,
    listener_mask: u32,
    fade_seconds: f32,
) -> Handle<ZoneProfile> {
    let bindings = world.resource::<AudioZoneBindings>();
    let mut profile = ZoneProfile::default();
    insert_zone_override(
        &mut profile,
        &bindings.reverb_send,
        AudioReverbSend {
            bus: SettingOverride::set(bus.to_string()),
            level: SettingOverride::set(level),
            listener_mask: SettingOverride::set(listener_mask),
            fade_seconds: SettingOverride::set(fade_seconds),
        },
    )
    .unwrap();
    loaded(profile)
}

fn constant_clip(amplitude: f32) -> AudioClip {
    AudioClip::buffered(
        vec![amplitude; CLIP_FRAMES].into(),
        48_000,
        1,
        CLIP_FRAMES as u64,
        CLIP_FRAMES as f64 / 48_000.0,
    )
}

fn play_at(app: &mut App, position: Vec3) -> AudioVoiceId {
    let clip = constant_clip(0.5);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                placement: Some(AudioPlacement::At3D(position)),
                ..Default::default()
            },
        )
        .unwrap()
}

fn set_listener(app: &App, position: Vec3) {
    AudioState::of(&app.world.resource::<Audio>())
        .set_listener(
            0,
            Some(AudioListener {
                position,
                ..Default::default()
            }),
        )
        .unwrap();
}

fn set_listener_2d(app: &App, position: Vec2) {
    set_listener(app, position.extend(0.0));
    AudioState::of(&app.world.resource::<Audio>())
        .set_listener_zone_filter(
            0,
            acacia_audio_spatial::spatial::listeners::ListenerZoneFilter {
                dimension: AudioGeometryDimension::TwoD,
                layers: ZoneLayerMask::ALL.value(),
            },
        )
        .unwrap();
}

fn render(app: &App, frames: usize) -> Vec<f32> {
    AudioState::of(&app.world.resource::<Audio>()).render(frames).unwrap()
}

fn rms(samples: &[f32]) -> f32 {
    let energy: f32 = samples.iter().map(|sample| sample * sample).sum();
    (energy / samples.len() as f32).sqrt()
}

/// Run a frame and measure the settled second half of a tenth of a second.
fn level(app: &mut App) -> f32 {
    app.run_once();
    let samples = render(app, 4_800);
    rms(&samples[samples.len() / 2..])
}

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= expected.abs() * 0.01 + 1e-6,
        "{actual} != {expected}"
    );
}

#[test]
fn a_listener_hears_through_an_open_portal_and_closing_it_drops_the_level() {
    let mut app = offline_app();
    let voice = play_at(&mut app, Vec3::new(2.0, 0.0, 0.0));
    set_listener(&app, Vec3::new(8.0, 0.0, 0.0));
    let direct = level(&mut app);
    assert!(direct > 0.001, "{direct}");

    spawn_room(&mut app, room("Hall"), HALL);
    spawn_room(&mut app, room("Kitchen"), KITCHEN);
    let portal = spawn_door(&mut app, 1.0);
    close(level(&mut app), direct);
    let route = |app: &App| {
        let paths = AudioState::of(&app.world.resource::<Audio>()).voice_paths(voice);
        paths.0[0].map(|path| path.gain)
    };
    assert_eq!(route(&app), Some(1.0));

    app.world
        .get_component_mut::<AudioPortal>(portal)
        .unwrap()
        .set_openness(0.5)
        .unwrap();
    close(level(&mut app), direct * 0.5);
    assert_eq!(route(&app), Some(0.5));

    app.world
        .get_component_mut::<AudioPortal>(portal)
        .unwrap()
        .set_openness(0.0)
        .unwrap();
    assert_eq!(level(&mut app), 0.0);
    assert_eq!(route(&app), Some(0.0));

    app.world
        .get_component_mut::<AudioPortal>(portal)
        .unwrap()
        .set_openness(1.0)
        .unwrap();
    close(level(&mut app), direct);
}

#[test]
fn a_room_with_no_portal_blocks_sound_and_removing_it_restores_the_route() {
    let mut app = offline_app();
    let voice = play_at(&mut app, Vec3::new(2.0, 0.0, 0.0));
    set_listener(&app, Vec3::new(8.0, 0.0, 0.0));
    let direct = level(&mut app);
    let kitchen = spawn_room(&mut app, room("Kitchen"), KITCHEN);
    assert_eq!(level(&mut app), 0.0);
    app.world.despawn(kitchen);
    close(level(&mut app), direct);
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>()).voice_paths(voice),
        VoicePaths::default()
    );
}

/// The samples of a voice and listener in one space, in a scene with or without
/// rooms around them.
fn shared_space(with_rooms: bool) -> Vec<u32> {
    let mut app = offline_app();
    let voice = play_at(&mut app, Vec3::new(1.0, 0.5, 0.0));
    set_listener(&app, Vec3::new(-1.0, 0.0, 0.25));
    if with_rooms {
        spawn_room(&mut app, room("Hall"), HALL);
        spawn_room(&mut app, room("Kitchen"), KITCHEN);
        spawn_door(&mut app, 0.0);
    }
    let mut samples = Vec::new();
    for frames in [64, 113, 1_024] {
        app.run_once();
        samples.extend(render(&app, frames));
    }
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>()).voice_paths(voice),
        VoicePaths::default()
    );
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn a_voice_sharing_a_room_with_its_listener_renders_byte_identically() {
    let direct = shared_space(false);
    assert!(direct.iter().any(|sample| *sample != 0));
    assert_eq!(shared_space(true), direct);
}

#[test]
fn route_commands_are_sent_only_when_a_route_changes() {
    let config = AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 256,
        ..AudioMixerSettings::default()
    };
    let (tx, rx) = crossbeam_channel::bounded::<AudioCommand>(16);
    let mut audio = AudioState::new(tx, &config);
    let clip = constant_clip(0.5);
    let voice = audio
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                placement: Some(AudioPlacement::At3D(HALL)),
                ..Default::default()
            },
        )
        .unwrap();
    let drain = || rx.try_iter().count();
    drain();

    audio.update_room_paths(&RoomGraph2D::default(), &RoomGraph3D::default());
    assert_eq!(drain(), 0, "no rooms, no commands");

    let sphere_geom = |center, radius| {
        ZoneGeometry3D::prepare(&ZoneShape3D::Sphere { radius }, center, Quat::IDENTITY, Vec3::ONE).unwrap()
    };
    let (hall, hall_geom) = (room("Hall"), sphere_geom(HALL, 4.0));
    let (kitchen, kitchen_geom) = (room("Kitchen"), sphere_geom(KITCHEN, 4.0));
    let door = door(0.5);
    let door_geom = sphere_geom(Vec3::new(5.0, 0.0, 0.0), 1.0);
    let rooms = [(&hall, 0, &hall_geom), (&kitchen, 0, &kitchen_geom)];
    let portals = [(&door, &door_geom)];
    let graph = RoomGraph3D::new(&rooms, &portals);
    audio.update_room_paths(&RoomGraph2D::default(), &graph);
    assert_eq!(drain(), 0, "one space, no route");

    audio
        .set_listener(
            0,
            Some(AudioListener {
                position: KITCHEN,
                ..Default::default()
            }),
        )
        .unwrap();
    drain();
    audio.update_room_paths(&RoomGraph2D::default(), &graph);
    assert_eq!(drain(), 1, "the route appears");
    assert_eq!(audio.voice_paths(voice).0[0].map(|path| path.gain), Some(0.5));
    audio.update_room_paths(&RoomGraph2D::default(), &graph);
    assert_eq!(drain(), 0, "the route is unchanged");

    audio.update_room_paths(&RoomGraph2D::default(), &RoomGraph3D::default());
    assert_eq!(drain(), 1, "the rooms went away, so the route is cleared");
    assert_eq!(audio.voice_paths(voice), VoicePaths::default());
    audio.update_room_paths(&RoomGraph2D::default(), &RoomGraph3D::default());
    assert_eq!(drain(), 0, "nothing left to clear");
}

fn reverb_app() -> App {
    app_with_config(AudioMixerSettings {
        buses: vec![
            AudioBusConfig {
                name: "Dry".into(),
                id: Some(41),
                volume_db: -80.0,
                ..Default::default()
            },
            AudioBusConfig {
                name: "Verb".into(),
                id: Some(9),
                ..Default::default()
            },
            AudioBusConfig {
                name: "HallVerb".into(),
                id: Some(10),
                ..Default::default()
            },
        ],
        ..AudioMixerSettings::default()
    })
}

#[test]
fn a_room_owns_one_reverb_zone_that_follows_it() {
    let mut app = reverb_app();
    let profile = reverb_profile(&app.world, "Verb", 0.5, 0xFF, 0.0);
    let entity = spawn_room_at(
        &mut app,
        room("Hall"),
        HALL,
        ZoneShape3D::Sphere { radius: 4.0 },
        7,
        Some(profile),
    );
    app.run_once();
    app.run_once();
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let recorded = audio.reverb_sends().recorded();
        assert_eq!(recorded.buses[0], Some(AudioBusId::from_raw(9)));
        assert_eq!(recorded.rooms_3d.len(), 1);
        assert_eq!(recorded.rooms_3d[0].priority, 7);
        let send = recorded.rooms_3d[0].send.as_ref().unwrap();
        assert_eq!((send.level, send.blend_distance), (0.5, 0.0));
        assert!(recorded.soft_3d.is_empty());
    }

    let moved = Vec3::new(3.0, 0.0, 0.0);
    let updated_profile = reverb_profile(&app.world, "Verb", 0.25, 0xFF, 0.0);
    let mut wt = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(moved, wt.rotation(), wt.scale());
    app.world
        .get_component_mut::<Zone3D>(entity)
        .unwrap()
        .set_profile(updated_profile);
    app.run_once();
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let recorded = audio.reverb_sends().recorded();
        assert_eq!(recorded.rooms_3d.len(), 1);
        assert_eq!(recorded.rooms_3d[0].send.as_ref().unwrap().level, 0.25);
        assert_eq!(
            recorded.rooms_3d[0].geometry,
            acacia_zone::PlacedZone3D::Sphere {
                translation: moved.to_array(),
                radius: 4.0,
            }
        );
    }

    app.world.despawn(entity);
    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let recorded = audio.reverb_sends().recorded();
    assert!(recorded.rooms_3d.is_empty());
    assert_eq!(recorded.buses, [None; MAX_REVERB_BUSES]);
    assert!(audio.room_issues().is_empty(), "{:?}", audio.room_issues());
}

#[test]
fn an_unknown_reverb_bus_is_reported_and_makes_no_zone() {
    let mut app = reverb_app();
    let profile = reverb_profile(&app.world, "Nowhere", 0.5, 0xFF, 0.0);
    spawn_room_at(
        &mut app,
        room("Hall"),
        HALL,
        ZoneShape3D::Sphere { radius: 4.0 },
        0,
        Some(profile),
    );
    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(audio.reverb_sends().buses(), &[None; MAX_REVERB_BUSES]);
    assert_eq!(audio.room_issues().len(), 1, "{:?}", audio.room_issues());
    assert!(audio.room_issues()[0].contains("unknown audio bus name"));
}

#[test]
fn a_listener_in_a_room_sends_to_the_room_reverb_bus() {
    let measure = |with_bus: bool| {
        let mut app = reverb_app();
        let clip = constant_clip(0.5);
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    bus: AudioBusId::from_raw(41),
                    placement: Some(AudioPlacement::At3D(HALL)),
                    ..Default::default()
                },
            )
            .unwrap();
        let profile = with_bus.then(|| reverb_profile(&app.world, "Verb", 0.5, 0xFF, 0.0));
        spawn_room_at(
            &mut app,
            room("Hall"),
            HALL,
            ZoneShape3D::Sphere { radius: 4.0 },
            0,
            profile,
        );
        app.run_once();
        render(&app, 9_600);
        level(&mut app)
    };
    let dry = measure(false);
    let wet = measure(true);
    assert!(wet > dry * 100.0, "wet {wet}, dry {dry}");
}

/// A bank holding an event that plays a constant at `amplitude`, as a reference
/// a room can name.
fn tone(app: &App, name: &str, amplitude: f32) -> String {
    let banks = AudioState::of(&app.world.resource::<Audio>()).banks().clone();
    let bank = banks.create(name).unwrap();
    let clip = loaded(constant_clip(amplitude));
    banks
        .insert(bank, "clip", AudioBankAsset::try_from(&clip).unwrap())
        .unwrap();
    let definition = loaded(acacia_audio_event_model::AudioEvent::from(AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: name.into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single {
            clip: banks.asset_reference(bank, "clip").unwrap(),
        },
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }));
    banks
        .insert(bank, "tone", AudioBankAsset::try_from(&definition).unwrap())
        .unwrap();
    banks.asset_reference(bank, "tone").unwrap()
}

fn playing(app: &App) -> Vec<String> {
    let mut playing: Vec<_> = app.world.resource::<RoomTones>().playing.keys().cloned().collect();
    playing.sort();
    playing
}

/// Settle past a tone's start and any fade before measuring it.
fn settled_level(app: &mut App) -> f32 {
    app.run_once();
    app.run_once();
    render(app, 24_000);
    level(app)
}

#[test]
fn a_room_tone_follows_the_listener_between_rooms() {
    let mut app = offline_app();
    let hall_tone = tone(&app, "hall", 0.5);
    let kitchen_tone = tone(&app, "kitchen", 0.25);
    spawn_room(
        &mut app,
        room("Hall").with_room_tone(Some(hall_tone.clone())).unwrap(),
        HALL,
    );
    spawn_room(
        &mut app,
        room("Kitchen").with_room_tone(Some(kitchen_tone.clone())).unwrap(),
        KITCHEN,
    );
    spawn_door(&mut app, 1.0);

    set_listener(&app, HALL);
    let near = settled_level(&mut app);
    assert!(near > 0.1, "{near}");
    assert_eq!(playing(&app), std::slice::from_ref(&hall_tone));
    assert!(AudioState::of(&app.world.resource::<Audio>()).room_issues().is_empty());

    // Three metres from where it started: a tone left behind would attenuate.
    set_listener(&app, HALL + Vec3::new(3.0, 0.0, 0.0));
    close(settled_level(&mut app), near);
    assert_eq!(playing(&app), [hall_tone]);

    set_listener(&app, KITCHEN);
    close(settled_level(&mut app), near * 0.5);
    assert_eq!(playing(&app), [kitchen_tone]);

    set_listener(&app, OUTSIDE);
    assert_eq!(settled_level(&mut app), 0.0);
    assert!(playing(&app).is_empty());
}

#[test]
fn a_room_tone_plays_at_the_room_volume_and_rooms_sharing_it_do_not_restart_it() {
    let mut app = offline_app();
    let shared = tone(&app, "shared", 0.5);
    spawn_room(
        &mut app,
        room("Hall").with_room_tone(Some(shared.clone())).unwrap(),
        HALL,
    );
    let kitchen = spawn_room(
        &mut app,
        room("Kitchen").with_room_tone(Some(shared.clone())).unwrap(),
        KITCHEN,
    );
    spawn_door(&mut app, 1.0);

    set_listener(&app, HALL);
    let full = settled_level(&mut app);
    let event = app.world.resource::<RoomTones>().playing[&shared].event;
    assert!(event.is_some());

    app.world
        .get_component_mut::<AudioRoom>(kitchen)
        .unwrap()
        .set_room_tone_volume(0.5)
        .unwrap();
    set_listener(&app, KITCHEN);
    close(settled_level(&mut app), full * 0.5);
    assert_eq!(app.world.resource::<RoomTones>().playing[&shared].event, event);
}

/// A voice around a corner: straight to a door, then a right angle to the
/// listener, ten metres in all. A door this small leaves one way through it.
#[test]
fn a_corner_sounds_from_the_virtual_position_with_the_curve_applied() {
    let source = Vec3::ZERO;
    let listener = Vec3::new(5.0, 5.0, 0.0);

    let mut control = offline_app();
    play_at(&mut control, Vec3::new(5.0, -5.0, 0.0));
    set_listener(&control, listener);
    let at_the_virtual_position = level(&mut control);
    assert!(at_the_virtual_position > 0.001);

    let mut app = offline_app();
    play_at(&mut app, source);
    set_listener(&app, listener);
    spawn_room(&mut app, room("Hall"), HALL);
    spawn_room_at(
        &mut app,
        room("Kitchen"),
        Vec3::new(5.0, 7.0, 0.0),
        ZoneShape3D::Sphere { radius: 3.0 },
        0,
        None,
    );
    spawn_portal_at(
        &mut app,
        door(1.0),
        Vec3::new(5.0, 0.0, 0.0),
        ZoneShape3D::Sphere { radius: 0.001 },
    );
    let routed = level(&mut app);
    close(routed, at_the_virtual_position * 0.8);

    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_diffraction_settings(acacia_audio_spatial::schema::AudioDiffractionSettings {
            points: vec![(0.0, 0.0)],
            ..Default::default()
        })
        .unwrap();
    close(level(&mut app), at_the_virtual_position);
}

#[test]
fn a_room_tone_no_asset_can_satisfy_is_reported() {
    let mut app = offline_app();
    spawn_room(
        &mut app,
        room("Hall").with_room_tone(Some("bank:999/missing".into())).unwrap(),
        HALL,
    );
    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(audio.room_issues().len(), 1, "{:?}", audio.room_issues());
    assert!(audio.room_issues()[0].contains("room tone 'bank:999/missing'"));
}

#[test]
fn invalid_room_and_portal_zone_setups_emit_diagnostics() {
    let mut app = offline_app();
    spawn(&mut app, room("MissingZone"));

    let disabled_room = spawn_room(&mut app, room("DisabledZone"), HALL);
    app.world.set_component_enabled::<Zone3D>(disabled_room, false);

    let dual = spawn_room(&mut app, room("DualZone"), HALL);
    app.world
        .add_component(dual, Zone2D::default().with_shape(ZoneShape2D::Circle { radius: 2.0 }));

    spawn_room_at(&mut app, room("GlobalRoom"), HALL, ZoneShape3D::Global, 0, None);
    spawn_portal_at(&mut app, door(1.0), HALL, ZoneShape3D::Global);
    spawn_portal_at(
        &mut app,
        door(1.0).with_name("CapsulePortal").unwrap(),
        HALL,
        ZoneShape3D::Capsule {
            radius: 1.0,
            half_height: 1.0,
        },
    );

    spawn_room(&mut app, room("Hall3D"), HALL);
    spawn_room_2d(
        &mut app,
        room("Yard2D"),
        Vec2::new(10.0, 0.0),
        ZoneShape2D::Circle { radius: 4.0 },
        0,
        None,
    );
    spawn_portal_at(
        &mut app,
        AudioPortal::default()
            .with_name("CrossDim")
            .unwrap()
            .with_front_room(Some("Hall3D".into()))
            .unwrap()
            .with_back_room(Some("Yard2D".into()))
            .unwrap()
            .with_openness(1.0)
            .unwrap(),
        Vec3::new(5.0, 0.0, 0.0),
        ZoneShape3D::Sphere { radius: 1.0 },
    );

    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let issues = audio.room_issues();
    assert!(
        issues
            .iter()
            .any(|msg| msg.contains("MissingZone") && msg.contains("requires an enabled Zone2D or Zone3D")),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|msg| msg.contains("DisabledZone") && msg.contains("requires an enabled Zone2D or Zone3D")),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|msg| msg.contains("DualZone") && msg.contains("both enabled Zone2D and Zone3D")),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|msg| msg.contains("GlobalRoom") && msg.contains("Global Zone3D cannot define a boundary")),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|msg| msg.contains("portal 'Door'") && msg.contains("Box or Sphere Zone3D")),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|msg| msg.contains("CapsulePortal") && msg.contains("Box or Sphere Zone3D")),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|msg| msg.contains("CrossDim") && msg.contains("mismatched dimensions")),
        "{issues:?}"
    );
}

#[test]
fn room_and_soft_region_compose_without_double_counting_the_room_entity() {
    let mut app = reverb_app();
    let room_profile = reverb_profile(&app.world, "Verb", 1.0, 0xFF, 0.0);
    let soft_profile = reverb_profile(&app.world, "HallVerb", 1.0, 0xFF, 0.0);
    spawn_room_at(
        &mut app,
        room("Hall"),
        HALL,
        ZoneShape3D::Sphere { radius: 4.0 },
        0,
        Some(room_profile),
    );
    let soft = app.world.spawn();
    app.world.add_component(soft, WorldTransform3D::default());
    app.world.add_component(
        soft,
        Zone3D::default()
            .with_shape(ZoneShape3D::Sphere { radius: 4.0 })
            .with_priority(0)
            .with_layers(ZoneLayerMask::ALL.value())
            .with_profile(soft_profile),
    );

    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let mut sends = audio.reverb_sends().clone();
    let recorded = sends.recorded();
    assert_eq!(recorded.rooms_3d.len(), 1);
    assert_eq!(recorded.soft_3d.len(), 1);
    let mix = sends.mix(&audio.listeners());
    let slot = |id| {
        mix.buses
            .iter()
            .position(|bus| *bus == Some(AudioBusId::from_raw(id)))
            .unwrap()
    };
    assert!((mix.levels[0][slot(9)] - 0.5).abs() < 1e-6);
    assert!((mix.levels[0][slot(10)] - 0.5).abs() < 1e-6);
}

#[test]
fn listener_2d_zone_layers_filter_reverb_and_2d_room_tones_do_not_restart() {
    let mut app = reverb_app();
    let shared_tone = tone(&app, "shared2d", 0.5);
    let profile_layer2 = reverb_profile(&app.world, "Verb", 0.75, 0xFF, 0.0);
    let hall = spawn_room_2d(
        &mut app,
        room("Hall2D").with_room_tone(Some(shared_tone.clone())).unwrap(),
        Vec2::ZERO,
        ZoneShape2D::Circle { radius: 4.0 },
        0,
        Some(profile_layer2),
    );
    app.world.get_component_mut::<Zone2D>(hall).unwrap().set_layers(0b10);
    spawn_room_2d(
        &mut app,
        room("Yard2D").with_room_tone(Some(shared_tone.clone())).unwrap(),
        Vec2::new(10.0, 0.0),
        ZoneShape2D::Circle { radius: 4.0 },
        0,
        None,
    );

    let listener = app.world.spawn();
    app.world.add_component(
        listener,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vec2::ZERO)
            .to_world(),
    );
    app.world.add_component(
        listener,
        AudioListener2D::default()
            .with_index(0)
            .unwrap()
            .with_volume(1.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_zone_layers(ZoneLayerMask::new(0b01)),
    );

    app.run_once();
    app.run_once();
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let mix = audio.reverb_sends().clone().mix(&audio.listeners());
        assert_eq!(mix.levels[0], [0.0; MAX_REVERB_BUSES]);
    }
    let event = app.world.resource::<RoomTones>().playing[&shared_tone].event;
    assert!(event.is_some());

    app.world
        .get_component_mut::<AudioListener2D>(listener)
        .unwrap()
        .set_zone_layers(ZoneLayerMask::new(0b10));
    app.run_once();
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let mix = audio.reverb_sends().clone().mix(&audio.listeners());
        let slot = mix
            .buses
            .iter()
            .position(|bus| *bus == Some(AudioBusId::from_raw(9)))
            .unwrap();
        assert!((mix.levels[0][slot] - 0.75).abs() < 1e-6);
    }

    let mut wt = app.world.get_component_mut::<WorldTransform2D>(listener).unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 0.0), wt.rotation(), wt.scale());
    app.run_once();
    assert_eq!(app.world.resource::<RoomTones>().playing[&shared_tone].event, event);

    // Unused helper sanity check keeps clippy quiet across cfgs.
    let _ = AudioListener3D::default();
}
