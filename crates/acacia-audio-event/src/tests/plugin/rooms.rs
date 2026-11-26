use acacia_audio_clock::Fade;
use acacia_audio_device::AudioState;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_spatial::reverb_zone::ReverbZone;
use acacia_audio_spatial::reverb_zone::ReverbZoneBounds;
use acacia_audio_spatial::schema::AudioPortal;
use acacia_audio_spatial::schema::AudioRoom;
use acacia_loader::AssetLoaderPlugin;

use super::*;
use crate::AudioPlugin;
use acacia_audio_core::{AudioClip, BusId, VoiceId};
use acacia_audio_device::AudioBankAsset;
use acacia_audio_event_model::Timeline;
use acacia_audio_event_model::{Instrument, StealingMode};
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, config::BusConfig, state::options::PlayOptions,
};
use acacia_audio_spatial::spatial::paths::VoicePaths;
use acacia_audio_spatial::{spatial::ListenerState, spatial::listeners::AudioListener};

#[path = "emitters.rs"]
mod emitters;
#[path = "reflections.rs"]
mod reflections;
#[path = "surfaces.rs"]
mod surfaces;

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(10.0, 0.0, 0.0);
const OUTSIDE: Vec3 = Vec3::new(0.0, 50.0, 0.0);
const CLIP_FRAMES: usize = 480_000;

fn app_with_config(config: AudioConfig) -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        sample_rate: 48_000,
        buffer_size: 256,
        ..config
    });
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn offline_app() -> App {
    app_with_config(AudioConfig::default())
}

fn sphere(center: Vec3, radius: f32) -> ReverbZoneBounds {
    ReverbZoneBounds::Sphere { center, radius }
}

fn room(name: &str, center: Vec3) -> AudioRoom {
    AudioRoom {
        name: name.into(),
        bounds: sphere(center, 4.0),
        priority: 0,
        reverb_bus: None,
        reverb_level: 1.0,
        room_tone: None,
        room_tone_volume: 1.0,
        wall_material: None,
    }
}

fn door(openness: f32) -> AudioPortal {
    AudioPortal {
        name: "Door".into(),
        bounds: sphere(Vec3::new(5.0, 0.0, 0.0), 1.0),
        front_room: Some("Hall".into()),
        back_room: Some("Kitchen".into()),
        openness,
    }
}

fn spawn<T: acacia_ecs::Component>(app: &mut App, component: T) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, component);
    entity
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

fn play_at(app: &mut App, position: Vec3) -> VoiceId {
    let clip = constant_clip(0.5);
    app.world
        .resource_mut::<AudioState>()
        .play(
            &clip,
            &PlayOptions {
                looping: true,
                placement: Some(Placement::At3D(position)),
                ..Default::default()
            },
        )
        .unwrap()
}

fn set_listener(app: &App, position: Vec3) {
    app.world
        .resource::<AudioState>()
        .set_listener(
            0,
            Some(AudioListener {
                state: ListenerState {
                    position,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
}

fn render(app: &App, frames: usize) -> Vec<f32> {
    app.world.resource::<AudioState>().render(frames).unwrap()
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

    spawn(&mut app, room("Hall", HALL));
    spawn(&mut app, room("Kitchen", KITCHEN));
    let portal = spawn(&mut app, door(1.0));
    close(level(&mut app), direct);
    let route = |app: &App| {
        let paths = app.world.resource::<AudioState>().voice_paths(voice);
        paths.0[0].map(|path| path.gain)
    };
    assert_eq!(route(&app), Some(1.0));

    app.world
        .get_component_mut::<AudioPortal>(portal)
        .unwrap()
        .openness = 0.5;
    close(level(&mut app), direct * 0.5);
    assert_eq!(route(&app), Some(0.5));

    app.world
        .get_component_mut::<AudioPortal>(portal)
        .unwrap()
        .openness = 0.0;
    assert_eq!(level(&mut app), 0.0);
    assert_eq!(route(&app), Some(0.0));

    app.world
        .get_component_mut::<AudioPortal>(portal)
        .unwrap()
        .openness = 1.0;
    close(level(&mut app), direct);
}

#[test]
fn a_room_with_no_portal_blocks_sound_and_removing_it_restores_the_route() {
    let mut app = offline_app();
    let voice = play_at(&mut app, Vec3::new(2.0, 0.0, 0.0));
    set_listener(&app, Vec3::new(8.0, 0.0, 0.0));
    let direct = level(&mut app);
    let kitchen = spawn(&mut app, room("Kitchen", KITCHEN));
    assert_eq!(level(&mut app), 0.0);
    app.world.despawn(kitchen);
    close(level(&mut app), direct);
    assert_eq!(
        app.world.resource::<AudioState>().voice_paths(voice),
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
        spawn(&mut app, room("Hall", HALL));
        spawn(&mut app, room("Kitchen", KITCHEN));
        spawn(&mut app, door(0.0));
    }
    let mut samples = Vec::new();
    for frames in [64, 113, 1_024] {
        app.run_once();
        samples.extend(render(&app, frames));
    }
    assert_eq!(
        app.world.resource::<AudioState>().voice_paths(voice),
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
    let config = AudioConfig {
        sample_rate: 48_000,
        buffer_size: 256,
        ..AudioConfig::default()
    };
    let (tx, rx) = crossbeam_channel::bounded::<AudioCommand>(16);
    let mut audio = AudioState::new(tx, &config);
    let clip = constant_clip(0.5);
    let voice = audio
        .play(
            &clip,
            &PlayOptions {
                looping: true,
                placement: Some(Placement::At3D(HALL)),
                ..Default::default()
            },
        )
        .unwrap();
    let drain = || rx.try_iter().count();
    drain();

    audio.update_room_paths(&RoomGraph::default());
    assert_eq!(drain(), 0, "no rooms, no commands");

    let (hall, kitchen, door) = (room("Hall", HALL), room("Kitchen", KITCHEN), door(0.5));
    let rooms = [(&hall, hall.bounds), (&kitchen, kitchen.bounds)];
    let portals = [(&door, door.bounds)];
    let graph = RoomGraph::new(&rooms, &portals);
    audio.update_room_paths(&graph);
    assert_eq!(drain(), 0, "one space, no route");

    audio
        .set_listener(
            0,
            Some(AudioListener {
                state: ListenerState {
                    position: KITCHEN,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    drain();
    audio.update_room_paths(&graph);
    assert_eq!(drain(), 1, "the route appears");
    assert_eq!(
        audio.voice_paths(voice).0[0].map(|path| path.gain),
        Some(0.5)
    );
    audio.update_room_paths(&graph);
    assert_eq!(drain(), 0, "the route is unchanged");

    audio.update_room_paths(&RoomGraph::default());
    assert_eq!(drain(), 1, "the rooms went away, so the route is cleared");
    assert_eq!(audio.voice_paths(voice), VoicePaths::default());
    audio.update_room_paths(&RoomGraph::default());
    assert_eq!(drain(), 0, "nothing left to clear");
}

fn reverb_app() -> App {
    app_with_config(AudioConfig {
        buses: vec![
            BusConfig {
                name: "Dry".into(),
                id: Some(41),
                volume_db: -80.0,
                ..Default::default()
            },
            BusConfig {
                name: "Verb".into(),
                id: Some(9),
                ..Default::default()
            },
        ],
        ..AudioConfig::default()
    })
}

fn reverb_room() -> AudioRoom {
    AudioRoom {
        reverb_bus: Some("Verb".into()),
        reverb_level: 0.5,
        priority: 7,
        ..room("Hall", HALL)
    }
}

fn zones(app: &App) -> Vec<(acacia_audio_spatial::reverb_zone::ReverbZoneId, ReverbZone)> {
    app.world.resource::<AudioState>().reverb_zones().collect()
}

#[test]
fn a_room_owns_one_reverb_zone_that_follows_it() {
    let mut app = reverb_app();
    let entity = spawn(&mut app, reverb_room());
    app.run_once();
    app.run_once();
    let found = zones(&app);
    assert_eq!(found.len(), 1);
    let (id, zone) = found[0];
    assert_eq!(zone.bus, BusId(9));
    assert_eq!((zone.level, zone.priority), (0.5, 7));
    assert_eq!(zone.bounds, sphere(HALL, 4.0));
    assert_eq!(zone.blend_distance, 0.0);

    app.world
        .get_component_mut::<AudioRoom>(entity)
        .unwrap()
        .reverb_level = 0.25;
    let moved = Vec3::new(3.0, 0.0, 0.0);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: moved,
            ..Default::default()
        },
    );
    app.run_once();
    let found = zones(&app);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, id, "an edit keeps the zone");
    assert_eq!(found[0].1.level, 0.25);
    assert_eq!(found[0].1.bounds, sphere(moved, 4.0));

    app.world.despawn(entity);
    app.run_once();
    assert!(zones(&app).is_empty());
    assert!(app.world.resource::<AudioState>().room_issues().is_empty());
}

#[test]
fn an_unknown_reverb_bus_is_reported_and_makes_no_zone() {
    let mut app = reverb_app();
    let mut hall = reverb_room();
    hall.reverb_bus = Some("Nowhere".into());
    spawn(&mut app, hall);
    app.run_once();
    assert!(zones(&app).is_empty());
    let audio = app.world.resource::<AudioState>();
    assert_eq!(audio.room_issues().len(), 1, "{:?}", audio.room_issues());
    assert!(audio.room_issues()[0].contains("unknown reverb bus 'Nowhere'"));
}

#[test]
fn a_listener_in_a_room_sends_to_the_room_reverb_bus() {
    let measure = |with_bus: bool| {
        let mut app = reverb_app();
        let clip = constant_clip(0.5);
        app.world
            .resource_mut::<AudioState>()
            .play(
                &clip,
                &PlayOptions {
                    looping: true,
                    bus: BusId(41),
                    placement: Some(Placement::At3D(HALL)),
                    ..Default::default()
                },
            )
            .unwrap();
        let mut hall = reverb_room();
        if !with_bus {
            hall.reverb_bus = None;
        }
        spawn(&mut app, hall);
        app.run_once();
        render(&app, 9_600);
        level(&mut app)
    };
    let dry = measure(false);
    let wet = measure(true);
    assert!(wet > dry * 100.0, "wet {wet}, dry {dry}");
}

fn loaded<T: acacia_core::Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(value);
    handle
}

/// A bank holding an event that plays a constant at `amplitude`, as a reference
/// a room can name.
fn tone(app: &App, name: &str, amplitude: f32) -> String {
    let banks = app.world.resource::<AudioState>().banks().clone();
    let bank = banks.create(name).unwrap();
    let clip = loaded(constant_clip(amplitude));
    banks
        .insert(bank, "clip", AudioBankAsset::try_from(&clip).unwrap())
        .unwrap();
    let definition = loaded(AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: name.into(),
        bus: "Master".into(),
        priority: 128,
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single {
            clip: banks.asset_reference(bank, "clip").unwrap(),
        },
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    });
    banks
        .insert(bank, "tone", AudioBankAsset::try_from(&definition).unwrap())
        .unwrap();
    banks.asset_reference(bank, "tone").unwrap()
}

fn playing(app: &App) -> Vec<String> {
    let mut playing: Vec<_> = app
        .world
        .resource::<RoomTones>()
        .playing
        .keys()
        .cloned()
        .collect();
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
    spawn(
        &mut app,
        AudioRoom {
            room_tone: Some(hall_tone.clone()),
            ..room("Hall", HALL)
        },
    );
    spawn(
        &mut app,
        AudioRoom {
            room_tone: Some(kitchen_tone.clone()),
            ..room("Kitchen", KITCHEN)
        },
    );
    spawn(&mut app, door(1.0));

    set_listener(&app, HALL);
    let near = settled_level(&mut app);
    assert!(near > 0.1, "{near}");
    assert_eq!(playing(&app), std::slice::from_ref(&hall_tone));
    assert!(app.world.resource::<AudioState>().room_issues().is_empty());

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
    spawn(
        &mut app,
        AudioRoom {
            room_tone: Some(shared.clone()),
            ..room("Hall", HALL)
        },
    );
    let kitchen = spawn(
        &mut app,
        AudioRoom {
            room_tone: Some(shared.clone()),
            ..room("Kitchen", KITCHEN)
        },
    );
    spawn(&mut app, door(1.0));

    set_listener(&app, HALL);
    let full = settled_level(&mut app);
    let event = app.world.resource::<RoomTones>().playing[&shared].event;
    assert!(event.is_some());

    app.world
        .get_component_mut::<AudioRoom>(kitchen)
        .unwrap()
        .room_tone_volume = 0.5;
    set_listener(&app, KITCHEN);
    close(settled_level(&mut app), full * 0.5);
    assert_eq!(
        app.world.resource::<RoomTones>().playing[&shared].event,
        event
    );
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
    spawn(&mut app, room("Hall", HALL));
    spawn(
        &mut app,
        AudioRoom {
            bounds: sphere(Vec3::new(5.0, 7.0, 0.0), 3.0),
            ..room("Kitchen", KITCHEN)
        },
    );
    spawn(
        &mut app,
        AudioPortal {
            bounds: sphere(Vec3::new(5.0, 0.0, 0.0), 0.001),
            ..door(1.0)
        },
    );
    let routed = level(&mut app);
    close(routed, at_the_virtual_position * 0.8);

    app.world
        .resource_mut::<AudioState>()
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
    spawn(
        &mut app,
        AudioRoom {
            room_tone: Some("bank:999/missing".into()),
            ..room("Hall", HALL)
        },
    );
    app.run_once();
    let audio = app.world.resource::<AudioState>();
    assert_eq!(audio.room_issues().len(), 1, "{:?}", audio.room_issues());
    assert!(audio.room_issues()[0].contains("room tone 'bank:999/missing'"));
}
