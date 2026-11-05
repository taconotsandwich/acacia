//! Remote changes against the real service over loopback, on this thread as a
//! game's frame would run it. Every token here is a generated test value.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::config::db_to_linear;
use acacia_audio::{
    AudioEventDefinition, AudioEventInspection, AudioEvents, AudioInspection, AudioLiveContext,
    AudioLiveEdit, AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer, AudioPlugin, AudioState,
};
use acacia_loader::AssetLoaderPlugin;

use super::*;
use crate::live::LiveOptions;
use crate::mixer::load_mixer;

#[path = "remote/places.rs"]
mod places;

const TOKEN: &str = "12345678901234567890123456789012";
const OTHER_TOKEN: &str = "abcdefghijklmnopqrstuvwxyz012345";
const PATIENCE: Duration = Duration::from_secs(20);

const MIXER: &str = r#"type = "AudioMixerSettings"

[master]
volume_db = 0.0

[[buses]]
name = "Music"
id = 1
volume_db = -3.0

[[buses.effects]]
type = "Gain"
gain_db = -2.5

[[buses]]
name = "Return"
id = 2

[[sends]]
source = "Music"
target = "Return"
level = 0.5

[[vcas]]
name = "Group"
volume_db = -1.5

[bus_bindings]

[[bus_bindings.parameters]]
name = "Level"
flags = "GLOBAL"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 0.5 }
"#;

fn quick() -> LiveOptions {
    LiveOptions {
        inspect_every: Duration::from_millis(30),
        stall_after: Duration::from_millis(100),
        give_up_after: Duration::from_secs(60),
        retry_every: Duration::from_millis(20),
    }
}

/// The audio of one run of a game.
struct Audio {
    state: AudioState,
    mixer: AudioMixer,
    events: AudioEvents,
    _app: App,
}

impl Audio {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(load_mixer(MIXER).unwrap());
        app.add_plugin(AudioPlugin::without_output());
        let state = app.world.remove_resource::<AudioState>().unwrap();
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let events = app.world.remove_resource::<AudioEvents>().unwrap();
        Self {
            state,
            mixer,
            events,
            _app: app,
        }
    }

    fn frame(&mut self, service: &mut AudioLiveUpdate) {
        self.state.render(4_800).unwrap();
        self.state.reconcile_voices();
        let mut context = AudioLiveContext {
            audio: &mut self.state,
            mixer: &mut self.mixer,
            events: Some(&mut self.events),
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        service.poll(&mut context).unwrap();
    }

    fn snapshot(&self) -> AudioInspection {
        AudioInspection::capture(&self.state, &self.mixer, Some(&self.events), None)
    }

    fn volume(&self, bus: &str) -> f32 {
        let mix = self.snapshot();
        mix.buses
            .iter()
            .find(|held| held.path == bus)
            .unwrap()
            .volume
    }
}

fn service(token: &str) -> AudioLiveUpdate {
    AudioLiveUpdate::bind(AudioLiveUpdateOptions {
        token: token.to_owned(),
        ..AudioLiveUpdateOptions::default()
    })
    .unwrap()
}

fn texts() -> Texts {
    Texts {
        mixer: MIXER.to_owned(),
        assets: HashMap::new(),
    }
}

fn no_asset(_: &AudioEventInspection) -> Result<String, String> {
    Err("No such asset here.".to_owned())
}

fn run_until(
    session: &mut RemoteSession,
    audio: &mut Audio,
    game: &mut AudioLiveUpdate,
    what: &str,
    done: impl Fn(&RemoteSession) -> bool,
) {
    let start = Instant::now();
    while !done(session) {
        assert!(
            start.elapsed() < PATIENCE,
            "{what}: {}, {}",
            session.status_text(),
            session.notes_text()
        );
        audio.frame(game);
        session.update(&texts());
        sleep(Duration::from_millis(1));
    }
}

fn connected(audio: &mut Audio, game: &mut AudioLiveUpdate) -> RemoteSession {
    let mut session = RemoteSession::default();
    let address = game.status().address.to_string();
    session.connect(&address, TOKEN, quick()).unwrap();
    run_until(&mut session, audio, game, "the first report", |session| {
        session.observation().is_some()
    });
    session
}

/// Play on the control `key` of the newest report.
fn play(session: &mut RemoteSession, key: &str, value: &str) {
    let observation = session.observation().unwrap().clone();
    let list = controls(&observation.snapshot);
    let control = list.iter().find(|control| control.key == key).unwrap();
    session
        .play(control.edit(value).unwrap(), &no_asset)
        .unwrap();
}

fn runtime_of(session: &RemoteSession) -> u64 {
    session.observation().unwrap().runtime
}

fn number(value: f64) -> RemoteValue {
    RemoteValue::Number(value)
}

fn music_volume() -> RemoteTarget {
    RemoteTarget::BusVolume {
        bus: "Music".to_owned(),
    }
}

#[test]
fn an_edit_still_unanswered_names_the_file_its_base_is_read_from() {
    let mut audio = Audio::new();
    let definition: AudioEventDefinition = toml::from_str(places::EVENT).unwrap();
    let event = audio.events.create(Arc::new(definition)).unwrap();
    let mut game = service(TOKEN);
    let mut session = connected(&mut audio, &mut game);
    let observation = session.observation().unwrap().clone();
    let list = controls(&observation.snapshot);
    let key = format!("event footstep {} surface", event.0);
    let control = list.iter().find(|control| control.key == key).unwrap();
    let edit = control.edit("0.75").unwrap();
    session.play(edit, &|_| Ok("footstep".to_owned())).unwrap();
    assert!(session.changes().is_empty());
    assert_eq!(session.homes(), [RemoteHome::Asset("footstep".to_owned())]);
}

#[test]
fn a_voice_played_on_the_real_game_keeps_nothing() {
    let mut audio = Audio::new();
    let mut game = service(TOKEN);
    let clip = acacia_audio::AudioClip::buffered(vec![0.25; 4_800].into(), 48_000, 1, 4_800, 0.1);
    let options = acacia_audio::PlayOptions {
        looping: true,
        ..Default::default()
    };
    let voice = audio.state.play(&clip, &options).unwrap();
    let mut session = connected(&mut audio, &mut game);
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "the voice shows",
        |session| {
            let mix = &session.observation().unwrap().snapshot;
            mix.voices.iter().any(|held| held.id == voice)
        },
    );
    play(&mut session, &format!("voice {}", voice.0), "0.5");
    run_until(&mut session, &mut audio, &mut game, "it plays", |session| {
        session.notes_text().contains("A voice lasts")
    });
    assert!(session.changes().is_empty());
    assert_eq!(session.pending(&texts()), 0);
}

#[test]
fn a_game_that_restarts_keeps_what_was_played_and_is_sent_nothing_again() {
    let mut audio = Audio::new();
    let mut game = service(TOKEN);
    let address = game.status().address;
    let mut session = connected(&mut audio, &mut game);
    play(&mut session, "bus Music", "-6.5");
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "it is kept",
        |session| session.changes().len() == 1,
    );
    let first_run = runtime_of(&session);
    let kept = session.changes()[0].clone();
    assert_eq!(kept.target, music_volume());
    assert_eq!(kept.value, number(-6.5));
    assert_eq!(kept.base, Some(number(-3.0)));
    assert_eq!(kept.runtime, first_run);
    assert!((audio.volume("Music") - db_to_linear(-6.5)).abs() < 1e-3);

    drop(game);
    drop(audio);
    let start = Instant::now();
    while session.status_text() == "Live." {
        assert!(start.elapsed() < PATIENCE, "the loss goes unseen");
        session.update(&texts());
        sleep(Duration::from_millis(1));
    }
    assert_eq!(session.changes(), std::slice::from_ref(&kept));
    // Played into the gap, from a report of the run that is gone.
    play(&mut session, "bus Return", "-1");

    let mut audio = Audio::new();
    let before = audio.volume("Music");
    let mut game = AudioLiveUpdate::bind(AudioLiveUpdateOptions {
        address,
        token: TOKEN.to_owned(),
        ..AudioLiveUpdateOptions::default()
    })
    .unwrap();
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "the new run reports",
        |session| {
            session.observation().unwrap().runtime != first_run && session.status_text() == "Live."
        },
    );
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "the gap's edit is answered",
        |session| !session.notes_text().is_empty(),
    );
    assert_eq!(session.changes(), std::slice::from_ref(&kept));
    assert!(
        session
            .rows_text(&texts())
            .contains("played on an earlier run")
    );
    assert_eq!(audio.volume("Music"), before, "nothing is replayed");
    assert_eq!(session.pending(&texts()), 1);

    play(&mut session, "bus Music", "-9");
    let second_run = runtime_of(&session);
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "the row moves",
        |session| session.changes()[0].value == number(-9.0),
    );
    assert_eq!(session.changes().len(), 1);
    assert_eq!(session.changes()[0].runtime, second_run);
    assert_eq!(session.changes()[0].base, Some(number(-3.0)));
    assert!(!session.rows_text(&texts()).contains("earlier run"));
    assert!((audio.volume("Music") - db_to_linear(-9.0)).abs() < 1e-3);

    session.disconnect();
    assert_eq!(session.status_text(), "Not connected.");
    assert_eq!(session.changes().len(), 1);
}

#[test]
fn a_wrong_token_is_refused_and_keeps_nothing() {
    let mut audio = Audio::new();
    let mut game = service(TOKEN);
    let address = game.status().address.to_string();
    let mut session = RemoteSession::default();

    assert!(
        session
            .connect("nowhere", TOKEN, quick())
            .unwrap_err()
            .contains("nowhere")
    );
    assert!(
        session
            .connect(&address, "", quick())
            .unwrap_err()
            .contains("token")
    );
    assert_eq!(session.status_text(), "Not connected.");

    session.connect(&address, OTHER_TOKEN, quick()).unwrap();
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "the refusal",
        |session| session.status_text().contains("authentication failed"),
    );
    let before = audio.volume("Music");
    let edit = AudioLiveEdit::MasterVolume { volume: 0.5 };
    assert!(session.play(edit, &no_asset).is_err());
    assert!(session.observation().is_none());
    assert!(session.changes().is_empty());
    assert!(!session.status_text().contains(OTHER_TOKEN));

    session.connect(&address, TOKEN, quick()).unwrap();
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "the right token",
        |session| session.observation().is_some(),
    );
    assert_eq!(audio.volume("Music"), before);
    play(&mut session, "bus Music", "-6.5");
    run_until(
        &mut session,
        &mut audio,
        &mut game,
        "it is kept",
        |session| session.changes().len() == 1,
    );
}

#[test]
fn an_edit_the_restarted_game_refuses_keeps_nothing_until_played_again() {
    let mut first = Audio::new();
    let mut game = service(TOKEN);
    let mut session = connected(&mut first, &mut game);
    let first_run = runtime_of(&session);
    play(&mut session, "bus Music", "-6.5");

    let mut restarted = Audio::new();
    let before = restarted.volume("Music");
    run_until(
        &mut session,
        &mut restarted,
        &mut game,
        "the refusal",
        |session| session.notes_text().contains("restarted before"),
    );
    assert!(session.changes().is_empty());
    assert_eq!(restarted.volume("Music"), before);

    run_until(
        &mut session,
        &mut restarted,
        &mut game,
        "the new run reports",
        |session| session.observation().unwrap().runtime != first_run,
    );
    play(&mut session, "bus Music", "-6.5");
    run_until(
        &mut session,
        &mut restarted,
        &mut game,
        "it is kept",
        |session| session.changes().len() == 1,
    );
    assert_eq!(session.changes()[0].runtime, runtime_of(&session));
    assert!((restarted.volume("Music") - db_to_linear(-6.5)).abs() < 1e-3);
}
