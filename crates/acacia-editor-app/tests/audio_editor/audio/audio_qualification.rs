//! The whole audio workflow, as one person does it in one project and one
//! editor session: a sound imported and auditioned, a mix with an effect, an
//! event and a source graph on it, game syncs, music and a spatial setup, all
//! saved, closed and reopened, then played with a live edit, recorded,
//! profiled and shipped. Each step plays what the steps before it made, and
//! holds the samples to what the windows said.
//!
//! What stands in for what a person would have:
//! - the game in Play is the monitor's game, real audio and a real live
//!   service polled from this thread, under the stand-in Play backend;
//! - the audition's samples are not read, only what the preview holds: its
//!   render is a library test's;
//! - the spatial scene is built by hand in an engine, as the game's would be,
//!   around the material the window saved;
//! - the shipped step serves the project's imports to an engine on manual
//!   output and loads the saved event by its asset id. A packed `.pak` played
//!   by the runtime is the ignored acacia-test-runner tests' proof.

#[path = "audio_qualification/authoring.rs"]
mod authoring;
#[path = "audio_qualification/live.rs"]
mod live;
#[path = "audio_qualification/mix.rs"]
mod mix;
#[path = "audio_qualification/packaged.rs"]
mod packaged;
#[path = "audio_qualification/sound.rs"]
mod sound;
#[path = "audio_qualification/syncs.rs"]
mod syncs;

use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::AudioMixerInternal as _;
use std::sync::Arc;

use acacia_audio::{Audio, AudioClip, AudioMixer, AudioMixerSettings, AudioPlayOptions, engine::AudioState};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};

use crate::audio_authoring::audio_event::stage::Stage;
use crate::audio_authoring::audio_monitor::game;
use crate::audio_documents::{AUDIO_WINDOW, Documents};
use crate::*;

const SOUND: &str = "assets/qualify/tone.wav";
const SOUND_REFERENCE: &str = "project://assets/qualify/tone.wav";
const MIXER_PATH: &str = "settings/project/audio_mixer.acaciadata";
const EVENT_PATH: &str = "assets/audio/theme.acaciadata";
/// What the sound holds, every sample of it.
const LEVEL: f32 = 0.5;
/// What the effect on Music leaves of a sound.
const EFFECT: f32 = 0.5;
/// Long enough for a level to come to rest, and short of the sound's end.
const REST: usize = 4_800;

/// One person's session: the editor, the window in front, and what the steps
/// so far have made that the next ones play.
struct Flow {
    editor: Documents,
    shown: &'static str,
    /// The sound as the import baked it.
    sound: Vec<u8>,
}

impl Flow {
    fn start() -> Self {
        let editor = game::editor(AUDIO_WINDOW);
        editor
            .thread
            .handle()
            .with_services(|_| set_preview_output(PreviewOutput::Manual))
            .unwrap();
        Self {
            editor,
            shown: AUDIO_WINDOW,
            sound: Vec::new(),
        }
    }

    /// Bring `window` up where the one in front shows, the way the Window
    /// menu does, and wait for its `landmark`.
    fn visit(&mut self, window: &'static str, landmark: &str) {
        if self.shown != window {
            self.editor.show_over(self.shown, window);
            self.shown = window;
        }
        self.editor
            .settle(&format!("{window} shows {landmark}"), |editor| editor.has(landmark));
    }

    /// The id the project gave the asset at `path`.
    fn asset_id(&self, path: &'static str) -> String {
        self.editor
            .thread
            .handle()
            .with_session(move |session| {
                session
                    .snapshot()
                    .assets
                    .iter()
                    .find(|asset| asset.path == path)
                    .map(|asset| asset.id.clone())
            })
            .unwrap()
            .unwrap_or_else(|| panic!("no asset at {path}"))
    }

    fn mixer(&self) -> AudioMixerSettings {
        load_mixer(&self.editor.disk(MIXER_PATH)).unwrap()
    }

    /// An engine on the project's mix as it is saved now, the baked sound in
    /// its bank, and the reference that names it there.
    fn stage(&self) -> (Stage, String) {
        let stage = Stage::with(self.mixer());
        let reference = stage.sound("tone", &self.sound);
        (stage, reference)
    }
}

/// The sound `name` of the stage's bank.
fn clip(stage: &Stage, name: &str) -> Arc<AudioClip> {
    let state_audio = stage.app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let asset = state.banks().asset::<AudioClip>(stage.bank, name).unwrap();
    asset.get().unwrap()
}

/// The bus the stage's mix calls `name`.
fn bus(stage: &Stage, name: &str) -> acacia_audio::AudioBusId {
    stage.app.world.resource::<AudioMixer>().find_bus(name).unwrap()
}

/// Play the stage's sound `name` on `bus`, looping, as a game plays a clip.
fn play_on(stage: &mut Stage, name: &str, on: &str) {
    let (sound, bus) = (clip(stage, name), bus(stage, on));
    let options = AudioPlayOptions {
        bus,
        looping: true,
        ..Default::default()
    };
    let mut audio = stage.app.world.resource_mut::<Audio>();
    let state = AudioState::of_mut(&mut audio);
    state.play(&sound, &options).unwrap();
}

/// A level held to `wanted` to within a hundredth of it: a gain set by hand
/// comes out at any size.
#[track_caller]
fn assert_near(heard: f32, wanted: f32, what: &str) {
    assert!(
        (heard - wanted).abs() <= wanted.abs() * 0.01 + 1e-4,
        "{what}: heard {heard}, wanted {wanted}"
    );
}

#[test]
fn one_person_authors_plays_and_ships_audio_in_one_session() {
    let _turn = managed_session_turn();
    let mut flow = Flow::start();
    sound::import(&mut flow);
    sound::audition(&mut flow);
    mix::effect_on_music(&mut flow);
    authoring::event(&mut flow);
    authoring::source_graph(&mut flow);
    syncs::game_syncs(&mut flow);
    syncs::music(&mut flow);
    syncs::spatial(&mut flow);
    syncs::reopen(&mut flow);
    let (game, gain) = live::edit_in_play(&mut flow);
    live::record_and_profile(&mut flow, &game, gain);
    packaged::ship(&mut flow, gain);
    flow.editor.stop();
}
