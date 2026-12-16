//! The documents the spatial windows saved, played: a surface material on a room's
//! walls, and the reflection settings as the runtime reads them, from what the
//! project's import made of the file.

use std::time::{Duration, Instant};

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_audio::AudioReflectSettings;
use acacia_loader::{AssetServer, development::mount_project_imports};

use crate::audio_documents::{AUDIO_WINDOW, Documents, MATERIAL_PATH};

use super::super::panel::{SAVE, STATUS, TITLE};
use super::*;

const BRICK: &str = "project://assets/audio/brick.acaciadata";
const REFLECTIONS: &str = "assets/audio/reflections.acaciadata";

const VOICE_AT: Vec3 = [1.3, 0.7, -0.4];
const EAR_AT: Vec3 = [-1.1, -0.5, 0.9];

/// A box of a hall holding a source, a round yard off it, and a listener.
fn box_scene(ear: Vec3) -> impl FnOnce(&mut EditorSession) {
    move |session| {
        session.set_component_manifest(audio_manifest());
        assert!(session.new_world(None).is_success());
        place_with(
            session,
            "Hall",
            HALL,
            &[
                (ROOM, &[("Name", "Hall")]),
                (ZONE, &[("Shape", "Box"), ("Size", "10 6 8")]),
            ],
        );
        place_with(
            session,
            "Yard",
            YARD,
            &[
                (ROOM, &[("Name", "Yard")]),
                (ZONE, &[("Shape", "Sphere"), ("Radius", "10")]),
            ],
        );
        let voice = &[
            ("MinDistance", "1"),
            ("MaxDistance", "1000"),
            ("AudioAttenuationMode", "Inverse"),
            ("Looping", "true"),
            ("PlayOnStart", "true"),
        ];
        place(session, "voice", SOURCE, VOICE_AT, voice);
        place(session, "ear", LISTENER, ear, &[]);
    }
}

fn in_session<T: Send + 'static>(editor: &Documents, job: impl FnOnce(&mut EditorSession) -> T + Send + 'static) -> T {
    editor
        .thread
        .handle()
        .with_services(move |services| job(&mut services.session().borrow_mut()))
        .unwrap()
}

fn snapshot_of(editor: &Documents) -> EditorPanelSnapshot {
    in_session(editor, |session| session.snapshot())
}

fn node_of(editor: &Documents, name: &str) -> String {
    let snapshot = snapshot_of(editor);
    let node = snapshot.nodes.iter().find(|node| node.name == name);
    node.unwrap_or_else(|| panic!("no node {name}")).id.clone()
}

/// The voice's reflections as sources: where each sounds from and how loud.
fn reflected(played: &Played) -> Vec<(Vec3, f32)> {
    let audio = played.audio();
    audio
        .voice_reflections(played.voice())
        .iter()
        .map(|tap| (plus(VOICE_AT, tap.path.offset.to_array()), tap.path.gain))
        .collect()
}

/// What the voice and `reflected` come to with nothing else between them.
fn heard_plainly(snapshot: &EditorPanelSnapshot, reflected: &[(Vec3, f32)]) -> [f32; 2] {
    let mut sources = vec![(VOICE_AT, 1.0)];
    sources.extend_from_slice(reflected);
    Played::plain(snapshot, &sources)
}

#[test]
fn a_material_saved_here_is_what_the_walls_pass_and_the_bounces_keep() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, box_scene(YARD));
    editor.open_asset(MATERIAL_PATH);
    editor.choose_panel("Material");
    editor.settle("the material shows", |editor| editor.shown("material-name") == "brick");

    editor.type_into("material-occlusion", "0.6");
    editor.type_into("material-obstruction", "0.25");
    editor.type_into("material-absorption-low", "0.4");
    editor.type_into("material-absorption-mid", "0.5");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(MATERIAL_PATH);

    let hall = node_of(&editor, "Hall");
    in_session(&editor, move |session| {
        session.select_node(&hall);
    });
    editor.click("material-assign");
    let hall = node_of(&editor, "Hall");
    editor.settle("the hall names the material", |editor| {
        let snapshot = snapshot_of(editor);
        let node = snapshot.nodes.iter().find(|node| node.id == hall).unwrap();
        let room = AudioRoom::decode_component(&node.components[ROOM]).unwrap();
        room.wall_material.as_deref() == Some(BRICK)
    });

    // Through the wall, the saved transmission on the voice's way out.
    let snapshot = snapshot_of(&editor);
    let mut played = Played::scene(&snapshot, &[("brick", &saved)]);
    let heard = played.level();
    let path = played.path().expect("a way through the wall");
    assert_eq!(path.occlusion.occlusion, 0.6);
    assert_eq!(path.occlusion.obstruction, 0.25);
    close(
        heard,
        scaled(heard_plainly(&snapshot, &[]), (1.0 - 0.39) * (1.0 - 0.1)),
        "through the saved wall",
    );

    // Inside the room, the saved absorption on what comes back off its walls.
    let ear = node_of(&editor, "ear");
    in_session(&editor, move |session| {
        session.set_node_transform_3d(&ear, EAR_AT, [0.0, 0.0, 0.0, 1.0], [1.0; 3])
    });
    let snapshot = snapshot_of(&editor);
    let mut played = Played::scene(&snapshot, &[("brick", &saved)]);
    played
        .stage
        .engine
        .app
        .world
        .resource_mut::<AudioState>()
        .set_reflection_settings(AudioReflectSettings {
            enabled: true,
            ..Default::default()
        })
        .unwrap();
    let heard = played.level();
    let taps = reflected(&played);
    assert_eq!(taps.len(), 6, "a box has six walls");
    // One bounce keeps the root of what the mean of (0.4, 0.5, 0.3) leaves.
    for (at, gain) in &taps {
        assert!((gain - 0.6f32.sqrt()).abs() < 1e-5, "{at:?}: {gain}");
    }
    close(heard, heard_plainly(&snapshot, &taps), "the voice and its bounces");
    assert_eq!(played.issues(), Vec::<String>::new());
    editor.stop();
}

/// Import the file at `path` as it is now.
fn import(editor: &mut Documents, path: &'static str) {
    editor.settle("the document is an asset", |editor| {
        let snapshot = snapshot_of(editor);
        snapshot.assets.iter().any(|asset| asset.path == path)
    });
    in_session(editor, move |session| {
        let snapshot = session.snapshot();
        let asset = snapshot.assets.iter().find(|asset| asset.path == path);
        let reimported = session.reimport_asset(&asset.unwrap().id);
        assert!(reimported.is_success(), "{reimported:?}");
    });
}

/// `snapshot` in an engine served the project's imports the way Play is, run
/// until the reflection settings are in force.
fn with_settings(snapshot: &EditorPanelSnapshot, project: &std::path::Path) -> Played {
    let mut played = Played::scene(snapshot, &[]);
    mount_project_imports(
        played.stage.engine.app.world.resource_mut::<AssetServer>(),
        std::sync::Arc::new(ProjectImportStore::open(project).unwrap()),
        ImportTarget::editor(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !played.audio().reflection_settings().enabled {
        played.stage.update();
        assert!(
            Instant::now() < deadline,
            "the runtime never read the settings: {:?}",
            played.audio().reflection_settings_issue()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    played
}

/// The source's mirror images in the walls nearest the listener, nearest first.
const NEAREST_WALLS: [Vec3; 3] = [[1.3, 5.3, -0.4], [1.3, -6.7, -0.4], [1.3, 0.7, 8.4]];

/// Type the settings' limits, save them, and import the file.
fn save_limits(editor: &mut Documents, order: &str, count: &str, distance: &str, level: &str) {
    editor.type_into("reflect-max-order", order);
    editor.type_into("reflect-max-reflections", count);
    editor.type_into("reflect-max-distance", distance);
    editor.type_into("reflect-level", level);
    editor.click(SAVE);
    let count = format!("max_reflections = {count}");
    editor.settle("the limits are on disk", |editor| {
        editor.shown(STATUS) == "Saved" && editor.disk(REFLECTIONS).contains(&count)
    });
    import(editor, REFLECTIONS);
}

/// The reflections the imported settings let `snapshot`'s voice have, heard as they read.
fn heard_from(snapshot: &EditorPanelSnapshot, project: &std::path::Path) -> Vec<(Vec3, f32)> {
    let mut played = with_settings(snapshot, project);
    let heard = played.level();
    let taps = reflected(&played);
    close(heard, heard_plainly(snapshot, &taps), "the kept reflections");
    taps
}

#[test]
fn reflections_saved_here_are_read_from_their_import_and_heard() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window("acacia-audio.spatial", box_scene(EAR_AT));
    editor.settle("the hub shows", |editor| {
        !editor.shown("spatial-reflections").is_empty()
    });
    editor.click("spatial-reflections");
    editor.settle("the settings show", |editor| {
        editor.shown(TITLE).ends_with(" - Reflections") && editor.shown("reflect-enabled") == "Off"
    });
    editor.click("reflect-enabled");
    editor.settle("the switch is on", |editor| editor.shown("reflect-enabled") == "On");
    save_limits(&mut editor, "2", "32", "1000", "-6");

    // Every wall and every pair of walls, at the typed level: no material takes any.
    let snapshot = snapshot_of(&editor);
    let mut played = with_settings(&snapshot, editor.project.path());
    let settings = *played.audio().reflection_settings();
    assert_eq!(settings.max_order, 2);
    assert_eq!(settings.max_reflections, 32);
    assert_eq!(settings.max_distance, 1000.0);
    assert_eq!(settings.level_db, -6.0);
    let heard = played.level();
    let taps = reflected(&played);
    assert_eq!(taps.len(), 24, "six walls and eighteen pairs");
    let level = 10f32.powf(-6.0 / 20.0);
    for (at, gain) in &taps {
        assert!((gain - level).abs() < 1e-5, "{at:?}: {gain}");
    }
    close(heard, heard_plainly(&snapshot, &taps), "order two");

    // The typed count keeps the nearest of the six walls.
    save_limits(&mut editor, "1", "2", "1000", "-6");
    let taps = heard_from(&snapshot, editor.project.path());
    assert_eq!(taps.len(), 2, "{taps:?}");
    near(taps[0].0, NEAREST_WALLS[0]);
    near(taps[1].0, NEAREST_WALLS[1]);

    // The typed distance leaves the walls whose way back is shorter.
    save_limits(&mut editor, "1", "32", "8.5", "-6");
    let taps = heard_from(&snapshot, editor.project.path());
    assert_eq!(taps.len(), 3, "{taps:?}");
    for (tap, wall) in taps.iter().zip(NEAREST_WALLS) {
        near(tap.0, wall);
    }
    editor.stop();
}
