//! What the event comes to hold: a game sync renamed across the project, a music
//! loop and marker, and a wall's material, each played from what its window
//! saved. Then the documents are closed and opened again.

use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::RawId as _;
use acacia_audio::engine::Validate;
use std::f32::consts::FRAC_1_SQRT_2;

use acacia_audio::{
    AudioAttenuationMode, AudioBankAsset, AudioListener3D, AudioRoom, AudioSource3D, AudioSourceSettings,
    AudioSurfaceMaterialDefinition,
};
use acacia_audio_session_editor::document::parse_valid;
use acacia_core::AssetId;
use acacia_ecs::WorldTransform3D;
use acacia_loader::Handle;
use acacia_zone::{Zone3D, ZoneShape3D};

use super::*;
use crate::audio_authoring::audio_music::stage::Stage as MusicStage;
use crate::audio_documents::MATERIAL_PATH;

const GAME_SYNCS_WINDOW: &str = "acacia-audio.sync.game-syncs";
const DOCUMENT: &str = "audio-doc-status";

/// Where the voice and the ear stand: in a hall, and out in the yard.
const VOICE_AT: [f32; 3] = [1.3, 0.7, -0.4];
const EAR_AT: [f32; 3] = [40.0, 0.0, 0.0];
/// The first half lets the filters settle; the second is measured.
const MEASURED: usize = 9_600;
const BLOCK: usize = 128;

/// Author the parameter and its curve, hear it, then rename it for the whole
/// project and reach it by the new name.
pub(super) fn game_syncs(flow: &mut Flow) {
    flow.visit(AUDIO_WINDOW, DOCUMENT);
    let editor = &mut flow.editor;
    editor.choose_panel("Parameters");
    for (field, value) in [
        ("name", "gain"),
        ("kind", "continuous"),
        ("min", "0"),
        ("max", "1"),
        ("default", "1"),
        ("scope", "global"),
    ] {
        editor.type_into(&format!("sync-parameter-{field}"), value);
    }
    editor.click("sync-parameter-set");
    editor.settle("the parameter is listed", |editor| {
        editor.shown("sync-parameter-list").contains("gain: continuous")
    });
    editor.choose_panel("Automation");
    editor.type_into("sync-automation-parameter", "gain");
    editor.type_into("sync-automation-target", "volume");
    editor.click("sync-automation-add");
    editor.settle("the curve is listed", |editor| {
        editor.shown("sync-automation-list").contains("0: gain -> volume")
    });
    editor.type_into("sync-automation-points", "0:0, 1:1");
    editor.click("sync-automation-set");
    editor.settle("the curve has its points", |editor| {
        editor.shown("sync-automation-list").contains("linear, 2 points")
    });
    // These panels save each change as they make it.
    editor.settle_status("Saved");
    hear_the_sync(flow, "gain");

    flow.visit(GAME_SYNCS_WINDOW, "sync-manager-list");
    let editor = &mut flow.editor;
    editor.settle("the window lists the parameter", |editor| {
        editor.shown("sync-manager-list").contains("rtpc gain (global)")
    });
    editor.type_into("sync-manager-name", "gain");
    editor.type_into("sync-manager-value", "");
    editor.type_into("sync-manager-new-name", "drive");
    editor.click("sync-manager-rename");
    editor.settle("the rename reaches the event", |editor| {
        editor.shown("sync-manager-status") == "Renamed 'gain' to 'drive' in 1 document."
            && editor.disk(EVENT_PATH).contains("\"drive\"")
    });
    hear_the_sync(flow, "drive");
}

/// The saved event at the parameter's default, then at a half of it.
fn hear_the_sync(flow: &Flow, name: &str) {
    let saved = flow.editor.disk(EVENT_PATH);
    let (mut stage, reference) = flow.stage();
    stage.start(&saved.replace(SOUND_REFERENCE, &reference), 1);
    assert_near(stage.rest(REST), LEVEL * EFFECT, "the parameter's default");
    stage.events().set_global_parameter(name, 0.5).unwrap();
    assert_near(stage.rest(REST), LEVEL * EFFECT * 0.5, "the parameter at a half");
}

/// A loop and a marker typed on the event, played where their rows say. The one
/// sound changed is the clip's, to a ramp whose samples name the frame playing.
pub(super) fn music(flow: &mut Flow) {
    flow.visit(AUDIO_WINDOW, DOCUMENT);
    let editor = &mut flow.editor;
    editor.open_asset(EVENT_PATH);
    editor.open_panel("timeline-markers");
    editor.type_into("timeline-markers", "0.15 mid");
    editor.settle_status("Unsaved changes");
    editor.type_into("timeline-loop", "0.1..0.2 groove");
    editor.save();
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.contains("\"drive\""), "the rename stays: {saved}");

    let mut stage = MusicStage {
        engine: Stage::with(flow.mixer()),
        heard: Vec::new(),
        markers: Vec::new(),
    };
    let segment = stage.clip("segment", 32_000);
    stage.play(&saved.replace(SOUND_REFERENCE, &segment));
    let output = stage.output(14_400);
    let frame = |sample: usize| (output[sample * 2] / FRAC_1_SQRT_2 / EFFECT * 32768.0).round();
    assert_eq!(frame(9_599), 9_599.0, "the loop's last frame");
    assert_eq!(frame(9_600), 4_800.0, "back at the start of the loop");
    assert_eq!(stage.markers.first(), Some(&(0, 7_200)), "the marker");
}

/// The level of the sound in the hall, heard from the yard, with `wall` on the
/// hall's walls or with no rooms at all.
fn heard_from_the_yard(flow: &Flow, wall: Option<&AudioSurfaceMaterialDefinition>) -> f32 {
    let (mut stage, _) = flow.stage();
    let sound = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&sound));
    assert!(acacia_loader::engine::handle_set_loaded(
        &sound,
        (*clip(&stage, "tone")).clone()
    ));
    let settings = AudioSourceSettings {
        sound: Some(sound),
        bus: bus(&stage, "Music"),
        min_distance: 1.0,
        max_distance: 1000.0,
        attenuation_model: AudioAttenuationMode::Inverse,
        looping: true,
        play_on_start: true,
        ..Default::default()
    };
    if let Some(wall) = wall {
        AudioState::of(&stage.app.world.resource::<Audio>())
            .banks()
            .insert(
                stage.bank,
                "wall",
                AudioBankAsset::SurfaceMaterial(AssetId::new(), Arc::new(wall.clone().into())),
            )
            .unwrap();
    }
    let wall_material = wall.map(|_| format!("bank:{}/wall", stage.bank.raw()));
    let world = &mut stage.app.world;
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let mut place = |at: [f32; 3]| {
        let entity = world.spawn();
        let transform = acacia_ecs::engine::world_transform_3d(at.into(), glam::Quat::IDENTITY, glam::Vec3::ONE);
        world.add_component(entity, transform);
        entity
    };
    let (voice, ear, hall, yard) = (place(VOICE_AT), place(EAR_AT), place([0.0; 3]), place(EAR_AT));
    world.add_component(voice, AudioSource3D::from(settings));
    world.add_component(ear, AudioListener3D::default());
    if wall_material.is_some() {
        let room = |name: &str, wall_material| {
            AudioRoom::default()
                .with_name(name)
                .unwrap()
                .with_room_tone(None)
                .unwrap()
                .with_room_tone_volume(1.0)
                .unwrap()
                .with_wall_material(wall_material)
                .unwrap()
        };
        let walls = Zone3D::default()
            .with_shape(ZoneShape3D::cuboid([10.0, 6.0, 8.0].into()))
            .unwrap();
        let open = Zone3D::default().with_shape(ZoneShape3D::sphere(10.0)).unwrap();
        world.add_component(hall, room("Hall", wall_material));
        world.add_component(hall, walls);
        world.add_component(yard, room("Yard", None));
        world.add_component(yard, open);
    }

    stage.app.update();
    stage.app.update();
    let mut heard = Vec::with_capacity(MEASURED * 2);
    for _ in 0..MEASURED / BLOCK {
        let mut audio = stage.app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        heard.extend(state.render(BLOCK).unwrap());
        stage.app.update();
    }
    // Both ears together: the voice stands off to one side of the listener.
    let steady = &heard[heard.len() / 2..];
    let power = steady.iter().map(|sample| sample * sample).sum::<f32>();
    (power / (steady.len() / 2) as f32).sqrt()
}

/// A wall's material typed in its window, heard through at what the window shows.
pub(super) fn spatial(flow: &mut Flow) {
    flow.visit(AUDIO_WINDOW, DOCUMENT);
    let editor = &mut flow.editor;
    editor.open_asset(MATERIAL_PATH);
    editor.choose_panel("Material");
    editor.settle("the material shows", |editor| editor.shown("material-name") == "brick");
    editor.type_into("material-occlusion", "0.6");
    editor.settle_status("Unsaved changes");
    editor.type_into("material-obstruction", "0.25");
    editor.save();
    let occlusion: f32 = editor.shown("material-occlusion").parse().unwrap();
    let obstruction: f32 = editor.shown("material-obstruction").parse().unwrap();

    let saved = editor.disk(MATERIAL_PATH);
    let material = parse_valid(&saved, AudioSurfaceMaterialDefinition::validate).unwrap();
    let open = heard_from_the_yard(flow, None);
    let walled = heard_from_the_yard(flow, Some(&material));
    assert!(open > 1e-3, "the yard hears the voice: {open}");
    assert_near(
        walled / open,
        (1.0 - 0.65 * occlusion) * (1.0 - 0.4 * obstruction),
        "the sound through the saved wall",
    );
}

/// Close each document and open it again: its window reads what was saved, and
/// the event still plays as it did.
pub(super) fn reopen(flow: &mut Flow) {
    flow.visit(AUDIO_WINDOW, DOCUMENT);
    flow.editor.reopen(MATERIAL_PATH);
    flow.editor.reopen(EVENT_PATH);

    let saved = flow.editor.disk(EVENT_PATH);
    let (mut stage, reference) = flow.stage();
    stage.start(&saved.replace(SOUND_REFERENCE, &reference), 1);
    assert_near(stage.rest(REST), LEVEL * EFFECT, "the event opened again");
}
