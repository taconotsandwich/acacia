//! What the spatial panels authored, played: the components the Inspector stored
//! and the documents the windows saved, in an engine on no device, with what it
//! renders held to what the tool drew and the panel said.

use acacia_audio::AudioSourceComponent as _;
use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::RawId as _;
use acacia_audio::engine::Validate;
use std::sync::Arc;

use acacia_audio::spatial::paths::VoicePath;
use acacia_audio::{
    Audio, AudioBank, AudioBankAsset, AudioClip, AudioListener3D, AudioPortal, AudioRoom, AudioSource3D,
    AudioSourceDomain, AudioSourceKey, AudioSourceSettings, AudioSurfaceMaterialDefinition, AudioVoiceId,
    MultiPositionEmitter, engine::AudioState,
};
use acacia_audio_session_editor::document::parse_valid;
use acacia_core::AssetId;
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_editor::state::ComponentArrayOp;
use acacia_editor_theme::{DIM_TEXT, ERROR_TEXT, INFO_TEXT, Rgba8, WARN_TEXT};
use acacia_loader::Handle;
use acacia_node::NodeComponent;

use crate::audio_authoring::audio_music::stage::Stage;

use super::*;

#[path = "played/saved.rs"]
mod saved;

const ROOM: &str = "AudioRoom";
const PORTAL: &str = "AudioPortal";
const ZONE: &str = "Zone3D";
const SOURCE: &str = "AudioSource3D";
const LISTENER: &str = "AudioListener3D";
const EMITTER: &str = "MultiPositionEmitter";

const HALL: Vec3 = [0.0, 0.0, 0.0];
const YARD: Vec3 = [40.0, 0.0, 0.0];
/// Off the line between the rooms, so the way through it bends.
const DOOR: Vec3 = [20.0, 8.0, 0.0];
/// The door's point nearest the line between the rooms.
const CROSSING: Vec3 = [20.0, 7.0, 0.0];

/// The sRGB channels of a theme token's bytes, as the tool draws them.
const fn token(color: Rgba8) -> [f32; 4] {
    [
        color.red as f32 / 255.0,
        color.green as f32 / 255.0,
        color.blue as f32 / 255.0,
        color.alpha as f32 / 255.0,
    ]
}

/// The tool's colors for the ways sound takes: its whole statement to a person.
/// They are the theme's dim text, warn text, info text and error text.
const DIRECT: [f32; 4] = token(DIM_TEXT);
const DIFFRACTED: [f32; 4] = token(WARN_TEXT);
const TRANSMITTED: [f32; 4] = token(INFO_TEXT);
const BLOCKED: [f32; 4] = token(ERROR_TEXT);

const WALL_PATH: &str = "assets/audio/wall.acaciadata";
const WALL: &str = "type = \"acacia.audio.audiosurfacematerial\"\nname = \"wall\"\n\n[transmission]\nocclusion = 0.5\n";
const WALL_REFERENCE: &str = "project://assets/audio/wall.acaciadata";
const GONE_REFERENCE: &str = "project://assets/audio/gone.acaciadata";

const AMPLITUDE: f32 = 0.5;
const CLIP_FRAMES: usize = 480_000;
/// The first half lets ramps, filters and delays settle; the second is measured.
const RENDERED: usize = 9_600;

/// A source that holds one value, so its level reads as the gains on its way out.
fn sounding(mut settings: AudioSourceSettings) -> AudioSourceSettings {
    let sound = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&sound));
    assert!(acacia_loader::engine::handle_set_loaded(
        &sound,
        AudioClip::buffered(
            vec![AMPLITUDE; CLIP_FRAMES].into(),
            48_000,
            1,
            CLIP_FRAMES as u64,
            CLIP_FRAMES as f64 / 48_000.0,
        )
    ));
    settings.sound = Some(sound);
    settings
}

/// The one change a saved reference takes to play: the project's file is in a bank.
fn in_bank(reference: &str, bank: AudioBank) -> String {
    let name = reference
        .strip_prefix("project://assets/audio/")
        .and_then(|path| path.strip_suffix(".acaciadata"))
        .unwrap_or_else(|| panic!("{reference} names no audio document"));
    format!("bank:{}/{name}", bank.raw())
}

/// An engine with manual output.
struct Played {
    stage: Stage,
    voice: Option<Entity>,
}

impl Played {
    fn empty() -> Self {
        let mut stage = Stage::new();
        stage
            .engine
            .app
            .world
            .register_component::<WorldTransform3D>("WorldTransform3D");
        Self { stage, voice: None }
    }

    fn entity(&mut self, at: Vec3) -> Entity {
        let world = &mut self.stage.engine.app.world;
        let entity = world.spawn();
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(at.into(), glam::Quat::IDENTITY, glam::Vec3::ONE),
        );
        entity
    }

    /// The nodes of `snapshot` with the components as they are stored, and the
    /// saved `materials` in the bank their references come to name.
    fn scene(snapshot: &EditorPanelSnapshot, materials: &[(&str, &str)]) -> Self {
        let mut played = Self::empty();
        let bank = played.stage.engine.bank;
        for (name, saved) in materials {
            let material = parse_valid(saved, AudioSurfaceMaterialDefinition::validate).unwrap();
            played
                .audio()
                .banks()
                .insert(
                    bank,
                    name,
                    AudioBankAsset::SurfaceMaterial(AssetId::new(), Arc::new(material.into())),
                )
                .unwrap();
        }
        for node in &snapshot.nodes {
            let entity = played.entity(node.position);
            let world = &mut played.stage.engine.app.world;
            if let Some(stored) = node.components.get(ZONE) {
                world.add_component(entity, acacia_zone::Zone3D::decode_component(stored).unwrap());
            }
            if let Some(stored) = node.components.get(ROOM) {
                let mut room = AudioRoom::decode_component(stored).unwrap();
                let material = room.wall_material().map(|reference| in_bank(reference, bank));
                room.set_wall_material(material).unwrap();
                world.add_component(entity, room);
            }
            if let Some(stored) = node.components.get(PORTAL) {
                world.add_component(entity, AudioPortal::decode_component(stored).unwrap());
            }
            if let Some(stored) = node.components.get(LISTENER) {
                world.add_component(entity, AudioListener3D::decode_component(stored).unwrap());
            }
            if let Some(stored) = node.components.get(EMITTER) {
                let emitter = MultiPositionEmitter::decode_component(stored).unwrap();
                world.add_component(entity, emitter);
            }
            if let Some(stored) = node.components.get(SOURCE) {
                let source = AudioSource3D::decode_component(stored).unwrap();
                let settings = sounding(source.settings().clone());
                world.add_component(entity, AudioSource3D::from(settings));
                played.voice = Some(entity);
            }
        }
        played
    }

    /// `snapshot`'s source and listener with nothing between them, the source
    /// sounding from each place at that gain.
    fn plain(snapshot: &EditorPanelSnapshot, sources: &[(Vec3, f32)]) -> [f32; 2] {
        let mut played = Self::empty();
        let holding = |component: &str| {
            snapshot
                .nodes
                .iter()
                .find(|node| node.components.contains_key(component))
                .unwrap_or_else(|| panic!("no node holds {component}"))
        };
        let ear = holding(LISTENER);
        let entity = played.entity(ear.position);
        let listener = AudioListener3D::decode_component(&ear.components[LISTENER]).unwrap();
        played.stage.engine.app.world.add_component(entity, listener);
        let source = AudioSource3D::decode_component(&holding(SOURCE).components[SOURCE]).unwrap();
        for (at, gain) in sources {
            let entity = played.entity(*at);
            let settings = sounding(AudioSourceSettings {
                volume: source.settings().volume * gain,
                ..source.settings().clone()
            });
            played
                .stage
                .engine
                .app
                .world
                .add_component(entity, AudioSource3D::from(settings));
        }
        played.level()
    }

    fn audio(&self) -> impl std::ops::Deref<Target = AudioState> + '_ {
        acacia_ecs::Borrow::map(self.stage.engine.app.world.resource::<Audio>(), AudioState::of)
    }

    /// The steady level of each channel of the output.
    fn level(&mut self) -> [f32; 2] {
        self.stage.update();
        self.stage.update();
        let output = self.stage.output(RENDERED);
        let steady = &output[RENDERED..];
        [0, 1].map(|channel| {
            let power: f32 = steady
                .as_chunks::<2>()
                .0
                .iter()
                .map(|frame| frame[channel] * frame[channel])
                .sum();
            (power / (steady.len() / 2) as f32).sqrt()
        })
    }

    fn voice(&self) -> AudioVoiceId {
        let entity = self.voice.expect("the scene holds a source");
        let key = AudioSourceKey {
            entity,
            domain: AudioSourceDomain::Source3D,
        };
        let audio = self.audio();
        let voices = audio.tracked_audio_sources.get(&key);
        *voices.unwrap_or_default().first().expect("the source plays")
    }

    /// How the voice reaches the listener, if not straight.
    fn path(&self) -> Option<VoicePath> {
        self.audio().voice_paths(self.voice()).0[0]
    }

    fn issues(&self) -> Vec<String> {
        self.audio().room_issues().to_vec()
    }
}

/// The gain the occlusion filter has on a held value.
fn filtered(path: &VoicePath) -> f32 {
    (1.0 - 0.65 * path.occlusion.occlusion) * (1.0 - 0.4 * path.occlusion.obstruction)
}

fn scaled([left, right]: [f32; 2], gain: f32) -> [f32; 2] {
    [left * gain, right * gain]
}

#[track_caller]
fn close(heard: [f32; 2], expected: [f32; 2], what: &str) {
    for (heard_channel, expected_channel) in heard.iter().zip(expected) {
        assert!(
            (heard_channel - expected_channel).abs() <= expected_channel * 0.01 + 1e-5,
            "{what}: heard {heard:?}, expected {expected:?}"
        );
    }
}

#[track_caller]
fn silent(heard: [f32; 2], what: &str) {
    assert!(heard[0] < 1e-5 && heard[1] < 1e-5, "{what}: heard {heard:?}");
}

#[track_caller]
fn near(actual: Vec3, expected: Vec3) {
    assert!(distance(actual, expected) < 1e-3, "{actual:?} != {expected:?}");
}

fn plus([x, y, z]: Vec3, [a, b, c]: Vec3) -> Vec3 {
    [x + a, y + b, z + c]
}

/// The place `length` from `from`, in the direction of `to`.
fn toward(from: Vec3, to: Vec3, length: f32) -> Vec3 {
    let along = length / distance(from, to);
    plus(from, [0, 1, 2].map(|axis| (to[axis] - from[axis]) * along))
}

/// The line from `from` to `to`, if one is drawn.
fn line(lines: &[Line], from: Vec3, to: Vec3) -> Option<Line> {
    lines
        .iter()
        .find(|line| distance(line.from, from) < 1e-3 && distance(line.to, to) < 1e-3)
        .copied()
}

impl Spatial {
    /// Select `node` and commit each row, the way typing it does.
    fn type_rows(&self, node: &str, component: &str, rows: &[(&str, &str)]) {
        self.select(&self.node(node));
        for (field, value) in rows {
            self.type_value(component, field, value);
        }
    }

    /// What the tool draws for the selected source.
    fn way(&self) -> Vec<Line> {
        self.select(&self.node("voice"));
        self.drawn()
    }

    fn straight(&self, from: Vec3) -> [f32; 4] {
        let lines = self.way();
        line(&lines, from, YARD)
            .unwrap_or_else(|| panic!("a straight line to the listener: {lines:?}"))
            .color
    }

    fn put(&self, node: &str, at: Vec3) {
        let node = self.node(node);
        let done =
            self.session(move |session| session.set_node_transform_3d(&node, at, [0.0, 0.0, 0.0, 1.0], [1.0; 3]));
        assert!(done.is_success(), "{done:?}");
    }
}

/// Nodes holding the components and nothing else: the rows hold every value.
fn bare_scene(session: &mut EditorSession) {
    place_with(session, "Hall", HALL, &[(ROOM, &[]), (ZONE, &[])]);
    place_with(session, "Yard", YARD, &[(ROOM, &[]), (ZONE, &[])]);
    place_with(session, "door", DOOR, &[(PORTAL, &[]), (ZONE, &[])]);
    place(session, "voice", SOURCE, HALL, &[]);
    place(session, "ear", LISTENER, YARD, &[]);
}

/// A hall and a yard joined by an open door, every value typed in its row.
fn typed_scene() -> Spatial {
    let spatial = Spatial::on_project(|root| std::fs::write(root.join(WALL_PATH), WALL).unwrap(), bare_scene);
    spatial.type_rows("Hall", ROOM, &[("Name", "Hall")]);
    spatial.type_rows("Hall", ZONE, &[("Shape", "Sphere"), ("Radius", "10")]);
    spatial.type_rows("Yard", ROOM, &[("Name", "Yard")]);
    spatial.type_rows("Yard", ZONE, &[("Shape", "Sphere"), ("Radius", "10")]);
    spatial.type_rows(
        "door",
        PORTAL,
        &[
            ("Name", "door"),
            ("FrontRoom", "Hall"),
            ("BackRoom", "Yard"),
            ("Openness", "1"),
        ],
    );
    spatial.type_rows("door", ZONE, &[("Shape", "Sphere"), ("Radius", "1")]);
    spatial.type_rows(
        "voice",
        SOURCE,
        &[
            ("MinDistance", "30"),
            ("MaxDistance", "1000"),
            ("AudioAttenuationMode", "Inverse"),
            ("Looping", "true"),
            ("PlayOnStart", "true"),
        ],
    );
    spatial
}

/// The way around the door, as the tool draws it and as the engine sounds it.
#[track_caller]
fn heard_around(spatial: &Spatial, gain: f32) -> [f32; 2] {
    let lines = spatial.way();
    let leg = |from, to| line(&lines, from, to).map(|leg| leg.color);
    assert_eq!(leg(HALL, CROSSING), Some(DIFFRACTED), "{lines:?}");
    assert_eq!(leg(CROSSING, YARD), Some(DIFFRACTED), "{lines:?}");

    let snapshot = spatial.snapshot();
    let mut played = Played::scene(&snapshot, &[]);
    let heard = played.level();
    let path = played.path().expect("a way through the door");
    assert_eq!(path.gain, gain, "the door's openness");
    assert!(path.occlusion.obstruction > 0.0, "the way bends: {path:?}");
    // The voice sounds from as far off as the way it walks, past the crossing.
    let walked = distance(HALL, CROSSING) + distance(CROSSING, YARD);
    let around = toward(YARD, CROSSING, walked);
    near(plus(HALL, path.offset.to_array()), around);

    let unfiltered = Played::plain(&snapshot, &[(around, 1.0)]);
    let loud = (unfiltered[0].powi(2) + unfiltered[1].powi(2)).sqrt();
    let typed = AMPLITUDE * 30.0 / walked;
    assert!(
        (loud - typed).abs() < typed * 0.01,
        "the typed model and distance: {loud} != {typed}"
    );
    close(heard, scaled(unfiltered, gain * filtered(&path)), "around the door");
    assert_eq!(played.issues(), Vec::<String>::new());
    heard
}

/// The straight line, as the tool draws it, and silence from the engine.
#[track_caller]
fn heard_nothing(spatial: &Spatial, materials: &[(&str, &str)]) -> Vec<String> {
    assert_eq!(spatial.straight(HALL), BLOCKED);
    let mut played = Played::scene(&spatial.snapshot(), materials);
    silent(played.level(), "the way the tool shows blocked");
    assert_eq!(played.path().expect("a blocked way").gain, 0.0);
    played.issues()
}

/// The voice and the listener in one space, as the tool draws it and the engine
/// sounds it.
#[track_caller]
fn heard_direct(spatial: &Spatial, from: Vec3) {
    assert_eq!(spatial.straight(from), DIRECT);
    let snapshot = spatial.snapshot();
    let mut played = Played::scene(&snapshot, &[]);
    let heard = played.level();
    assert!(played.path().is_none(), "nothing between them");
    close(heard, Played::plain(&snapshot, &[(from, 1.0)]), "in one space");
}

#[test]
fn rooms_typed_here_sound_the_way_the_tool_draws_them() {
    let _turn = managed_session_turn();
    let spatial = typed_scene();

    let open = heard_around(&spatial, 1.0);

    spatial.type_rows("door", PORTAL, &[("Openness", "0.5")]);
    let ajar = heard_around(&spatial, 0.5);
    close(ajar, scaled(open, 0.5), "half open");

    spatial.type_rows("door", PORTAL, &[("Openness", "0")]);
    let issues = heard_nothing(&spatial, &[]);
    assert_eq!(issues, Vec::<String>::new(), "a closed door is no fault");
    spatial.type_rows("door", PORTAL, &[("Openness", "1")]);

    // The yard's typed bounds and priority say which room the hall's middle is in.
    spatial.type_rows("Yard", ZONE, &[("Radius", "45"), ("Priority", "5")]);
    heard_direct(&spatial, HALL);
    spatial.type_rows("Yard", ZONE, &[("Priority", "-5")]);
    close(heard_around(&spatial, 1.0), open, "the hall outranks the yard");

    spatial.type_rows("Yard", ZONE, &[("Priority", "5"), ("Shape", "Box"), ("Size", "90 2 2")]);
    heard_direct(&spatial, HALL);
    // Moved off them, the box holds neither: the listener has gone outdoors.
    spatial.put("Yard", [YARD[0], 5.0, YARD[2]]);
    let issues = heard_nothing(&spatial, &[]);
    assert_eq!(issues, Vec::<String>::new(), "outdoors is no fault");
    spatial.put("Yard", YARD);
    spatial.type_rows(
        "Yard",
        ZONE,
        &[("Shape", "Sphere"), ("Radius", "10"), ("Priority", "0")],
    );
    close(heard_around(&spatial, 1.0), open, "the rooms as they were");

    // A portal typed to no room joins nothing, and the engine says which.
    spatial.type_rows("door", PORTAL, &[("BackRoom", "Attic")]);
    let issues = heard_nothing(&spatial, &[]);
    assert_eq!(issues, ["portal 'door': unknown room 'Attic'"]);
    spatial.type_rows("door", PORTAL, &[("BackRoom", "Yard")]);
    close(heard_around(&spatial, 1.0), open, "the door joined again");
    spatial.stop();
}

#[test]
fn a_wall_material_typed_here_lets_through_what_the_tool_says() {
    let _turn = managed_session_turn();
    let spatial = typed_scene();
    spatial.type_rows("door", PORTAL, &[("Openness", "0")]);
    spatial.type_rows("Hall", ROOM, &[("WallMaterial", WALL_REFERENCE)]);

    assert_eq!(spatial.straight(HALL), TRANSMITTED);
    let snapshot = spatial.snapshot();
    let mut played = Played::scene(&snapshot, &[("wall", WALL)]);
    let heard = played.level();
    let path = played.path().expect("a way through the wall");
    assert_eq!(path.occlusion.occlusion, 0.5);
    assert_eq!(path.offset.to_array(), [0.0; 3], "from where it is");
    close(
        heard,
        scaled(Played::plain(&snapshot, &[(HALL, 1.0)]), 1.0 - 0.65 * 0.5),
        "through the wall",
    );

    // A material no asset answers: the tool draws no way, and the engine says why.
    spatial.type_rows("Hall", ROOM, &[("WallMaterial", GONE_REFERENCE)]);
    let issues = heard_nothing(&spatial, &[("wall", WALL)]);
    assert!(issues.iter().any(|issue| issue.contains("gone")), "{issues:?}");

    // Inside one room nothing stands between them, whatever its walls are.
    spatial.type_rows("door", PORTAL, &[("Openness", "1")]);
    let beside = [39.0, 0.0, 0.0];
    spatial.put("voice", beside);
    heard_direct(&spatial, beside);
    spatial.stop();
}

/// One emitter's rows: its positions and its mode, through the Inspector.
fn typed_emitter(spatial: &Spatial, mode: &str) {
    spatial.select(&spatial.node("voice"));
    // A new emitter already holds the first.
    for (index, position) in [["-3", "0", "0"], ["3", "0", "0"]].iter().enumerate() {
        if index > 0 {
            let stamp = spatial.row(EMITTER, "Positions").stamp;
            let edited = spatial.session(move |session| {
                let insert = InspectorFieldEdit::Array(ComponentArrayOp::Insert);
                session.edit_inspector_field(&stamp, insert)
            });
            assert!(edited.is_success(), "{edited:?}");
        }
        for (channel, value) in position.iter().enumerate() {
            let row = format!("Positions[{index}]");
            spatial.type_channel(EMITTER, &row, channel, value);
        }
    }
    spatial.type_value(EMITTER, "Mode", mode);
}

/// A source that is also an emitter, and a listener east of it.
fn emitter_scene(session: &mut EditorSession) {
    assert!(session.clear_selection().is_success());
    let (created, voice) = session.create_node_with_preset("voice", &[SOURCE, EMITTER], NodeDimension::D3);
    assert!(created.is_success(), "{created:?}");
    let voice = voice.unwrap();
    for (field, value) in [
        ("MinDistance", "1"),
        ("MaxDistance", "1000"),
        ("AudioAttenuationMode", "Inverse"),
        ("Looping", "true"),
        ("PlayOnStart", "true"),
    ] {
        let set = session.set_node_component_field(&voice, SOURCE, field, value);
        assert!(set.is_success(), "{field}: {set:?}");
    }
    place(session, "ear", LISTENER, [1.0, 0.0, 0.0], &[]);
}

const WEST: Vec3 = [-3.0, 0.0, 0.0];
const EAST: Vec3 = [3.0, 0.0, 0.0];

#[test]
fn positions_typed_here_are_where_the_emitter_sounds_from() {
    let _turn = managed_session_turn();
    let spatial = Spatial::open(emitter_scene);
    typed_emitter(&spatial, "SingleSource");

    let snapshot = spatial.snapshot();
    let mut played = Played::scene(&snapshot, &[]);
    let heard = played.level();
    near(played.path().expect("the nearest").offset.to_array(), EAST);
    assert!(
        heard[0] > heard[1],
        "a listener faces +z, east is on its left: {heard:?}"
    );
    close(heard, Played::plain(&snapshot, &[(EAST, 1.0)]), "the nearest");

    // The listener walks across, and the same rows sound from the other position.
    spatial.put("ear", [-1.0, 0.0, 0.0]);
    let snapshot = spatial.snapshot();
    let mut played = Played::scene(&snapshot, &[]);
    let heard = played.level();
    near(played.path().expect("the nearest").offset.to_array(), WEST);
    assert!(heard[1] > heard[0], "and west on its right: {heard:?}");
    close(heard, Played::plain(&snapshot, &[(WEST, 1.0)]), "the nearest");

    assert_eq!(played.issues(), Vec::<String>::new());
    spatial.stop();
}

#[test]
fn the_mode_typed_here_sounds_every_position() {
    let _turn = managed_session_turn();
    let spatial = Spatial::open(emitter_scene);
    typed_emitter(&spatial, "MultiSource");

    let snapshot = spatial.snapshot();
    let mut played = Played::scene(&snapshot, &[]);
    let heard = played.level();
    near(played.path().expect("the nearest").offset.to_array(), EAST);
    let taps = played.audio().voice_reflections(played.voice()).len();
    assert_eq!(taps, 1, "the other position");
    close(
        heard,
        Played::plain(&snapshot, &[(WEST, 1.0), (EAST, 1.0)]),
        "both positions",
    );
    spatial.stop();
}
