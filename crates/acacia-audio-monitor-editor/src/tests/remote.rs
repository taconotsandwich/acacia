//! Remote changes against the real service over loopback, on this thread as a
//! game's frame would run it. Every token here is a generated test value.

use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::RawId as _;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use acacia_app::App;
use acacia_audio::{
    AudioEventDefinition, AudioEventInspection, AudioEvents, AudioInspection, AudioLiveEdit, AudioMixer,
    AudioMixerSettings, AudioPlugin, engine::AudioMixerInternal as _, engine::AudioState,
};
use acacia_audio_mixer::config::db_to_linear;
use acacia_inspection::{InspectToken, PlaySessionId, RemoteInspectConfig, RemoteInspectionServer};
use acacia_loader::AssetLoaderPlugin;

use super::*;
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::live::LiveOptions;

#[path = "remote/places.rs"]
mod places;

pub(super) const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER_TOKEN: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const PATIENCE: Duration = Duration::from_secs(20);

const MIXER: &str = r#"type = "acacia.audio.audiomixersettings"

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
pub(super) struct Audio {
    state: AudioState,
    mixer: AudioMixer,
    events: AudioEvents,
    app: App,
    frame_count: u64,
}

impl Audio {
    pub(super) fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(load_mixer(MIXER).unwrap());
        app.add_plugin(AudioPlugin::without_output());
        let state = AudioState::from_audio(app.world.remove_resource::<acacia_audio::Audio>().unwrap());
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let events = app.world.remove_resource::<AudioEvents>().unwrap();
        Self {
            state,
            mixer,
            events,
            app,
            frame_count: 0,
        }
    }

    fn frame(&mut self, game: &RemoteInspectionServer) {
        self.state.render(4_800).unwrap();
        self.state.reconcile_voices();
        self.frame_count += 1;
        let placeholder_state = {
            let (tx, _) = crossbeam_channel::bounded(1);
            AudioState::new(tx, &AudioMixerSettings::default())
        };
        let placeholder_mixer =
            AudioMixer::new(placeholder_state.mixer_parts(), &AudioMixerSettings::default()).unwrap();
        let placeholder_events = AudioEvents::new(&placeholder_state, 1, 1).unwrap();
        let state = std::mem::replace(&mut self.state, placeholder_state);
        let mixer = std::mem::replace(&mut self.mixer, placeholder_mixer);
        let events = std::mem::replace(&mut self.events, placeholder_events);
        self.app.world.insert_resource(state.into_audio());
        self.app.world.insert_resource(mixer);
        self.app.world.insert_resource(events);
        game.drain(&mut self.app.world, self.frame_count);
        self.state = AudioState::from_audio(self.app.world.remove_resource::<acacia_audio::Audio>().unwrap());
        self.mixer = self.app.world.remove_resource::<AudioMixer>().unwrap();
        self.events = self.app.world.remove_resource::<AudioEvents>().unwrap();
    }

    fn snapshot(&self) -> AudioInspection {
        AudioInspection::capture(&self.state, &self.mixer, Some(&self.events), None)
    }

    fn volume(&self, bus: &str) -> f32 {
        let mix = self.snapshot();
        mix.buses.iter().find(|held| held.path == bus).unwrap().volume
    }
}

fn service_on(addr: Option<SocketAddr>, tok: &str) -> RemoteInspectionServer {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    RemoteInspectionServer::bind_from_world(
        RemoteInspectConfig::new(
            addr.unwrap_or_else(|| "127.0.0.1:0".parse().unwrap()),
            InspectToken::from_hex(tok).unwrap(),
        ),
        PlaySessionId::fresh(),
        &app.world,
    )
    .unwrap()
}

pub(super) fn service(tok: &str) -> RemoteInspectionServer {
    service_on(None, tok)
}

fn texts() -> Texts {
    Texts {
        mixer: MIXER.to_owned(),
        assets: HashMap::new(),
    }
}

fn no_asset(_: &AudioEventInspection) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    Err("No such asset here.".into())
}

pub(super) fn run_until(
    session: &mut RemoteSession,
    audio: &mut Audio,
    game: &RemoteInspectionServer,
    what: &str,
    done: impl Fn(&RemoteSession) -> bool,
) {
    acacia_benchmark_support::wait_until(what, Some(PATIENCE), || {
        if done(session) {
            return Some(());
        }

        audio.frame(game);
        session.update(&texts());

        None
    });
}

fn connected(audio: &mut Audio, game: &RemoteInspectionServer) -> RemoteSession {
    let mut session = RemoteSession::default();
    let address = game.local_addr().to_string();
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
    session.play(control.edit(value).unwrap(), &no_asset).unwrap();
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
    let game = service(TOKEN);
    let mut session = connected(&mut audio, &game);
    let observation = session.observation().unwrap().clone();
    let list = controls(&observation.snapshot);
    let key = format!("event footstep {} surface", event.raw());
    let control = list.iter().find(|control| control.key == key).unwrap();
    let edit = control.edit("0.75").unwrap();
    session.play(edit, &|_| Ok("footstep".to_owned())).unwrap();
    assert!(session.changes().is_empty());
    assert_eq!(session.homes(), [RemoteHome::Asset("footstep".to_owned())]);
}

#[test]
fn a_voice_played_on_the_real_game_keeps_nothing() {
    let mut audio = Audio::new();
    let game = service(TOKEN);
    let clip = acacia_audio::AudioClip::buffered(vec![0.25; 4_800].into(), 48_000, 1, 4_800, 0.1);
    let options = acacia_audio::AudioPlayOptions {
        looping: true,
        ..Default::default()
    };
    let voice = audio.state.play(&clip, &options).unwrap();
    let mut session = connected(&mut audio, &game);
    run_until(&mut session, &mut audio, &game, "the voice shows", |session| {
        let mix = &session.observation().unwrap().snapshot;
        mix.voices.iter().any(|held| held.id == voice)
    });
    play(&mut session, &format!("voice {}", voice.raw()), "0.5");
    run_until(&mut session, &mut audio, &game, "it plays", |session| {
        session.notes_text().contains("A voice lasts")
    });
    assert!(session.changes().is_empty());
    assert_eq!(session.pending(&texts()), 0);
}

#[test]
fn a_game_that_restarts_keeps_what_was_played_and_is_sent_nothing_again() {
    let mut audio = Audio::new();
    let game = service(TOKEN);
    let address = game.local_addr();
    let mut session = connected(&mut audio, &game);
    play(&mut session, "bus Music", "-6.5");
    run_until(&mut session, &mut audio, &game, "it is kept", |session| {
        session.changes().len() == 1
    });
    let first_run = runtime_of(&session);
    let kept = session.changes()[0].clone();
    assert_eq!(kept.target, music_volume());
    assert_eq!(kept.value, number(-6.5));
    assert_eq!(kept.base, Some(number(-3.0)));
    assert_eq!(kept.runtime, first_run);
    assert!((audio.volume("Music") - db_to_linear(-6.5)).abs() < 1e-3);

    drop(game);
    drop(audio);

    acacia_benchmark_support::wait_until("the loss goes unseen", Some(PATIENCE), || {
        if session.status_text() != "Live." {
            return Some(());
        }

        session.update(&texts());

        None
    });
    assert_eq!(session.changes(), std::slice::from_ref(&kept));
    // Played into the gap, from a report of the run that is gone.
    play(&mut session, "bus Return", "-1");

    let mut audio = Audio::new();
    let before = audio.volume("Music");
    let game = service_on(Some(address), TOKEN);
    run_until(&mut session, &mut audio, &game, "the new run reports", |session| {
        session.observation().unwrap().runtime != first_run && session.status_text() == "Live."
    });
    run_until(
        &mut session,
        &mut audio,
        &game,
        "the gap's edit is answered",
        |session| !session.notes_text().is_empty(),
    );
    assert_eq!(session.changes(), std::slice::from_ref(&kept));
    assert!(session.rows_text(&texts()).contains("played on an earlier run"));
    assert_eq!(audio.volume("Music"), before, "nothing is replayed");
    assert_eq!(session.pending(&texts()), 1);

    play(&mut session, "bus Music", "-9");
    let second_run = runtime_of(&session);
    run_until(&mut session, &mut audio, &game, "the row moves", |session| {
        session.changes()[0].value == number(-9.0)
    });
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
    let game = service(TOKEN);
    let address = game.local_addr().to_string();
    let mut session = RemoteSession::default();

    assert!(matches!(
        session.connect("nowhere", TOKEN, quick()).unwrap_err(),
        RemoteMixError::InvalidEndpoint { ref address, .. } if address == "nowhere"
    ));
    assert!(matches!(
        session.connect(&address, "", quick()).unwrap_err(),
        RemoteMixError::MissingToken
    ));
    assert_eq!(session.status_text(), "Not connected.");

    session.connect(&address, OTHER_TOKEN, quick()).unwrap();
    run_until(&mut session, &mut audio, &game, "the refusal", |session| {
        session.status_text().contains("invalid bearer token")
    });
    let before = audio.volume("Music");
    let edit = AudioLiveEdit::MasterVolume { volume: 0.5 };
    assert!(session.play(edit, &no_asset).is_err());
    assert!(session.observation().is_none());
    assert!(session.changes().is_empty());
    assert!(!session.status_text().contains(OTHER_TOKEN));

    session.connect(&address, TOKEN, quick()).unwrap();
    run_until(&mut session, &mut audio, &game, "the right token", |session| {
        session.observation().is_some()
    });
    assert_eq!(audio.volume("Music"), before);
    play(&mut session, "bus Music", "-6.5");
    run_until(&mut session, &mut audio, &game, "it is kept", |session| {
        session.changes().len() == 1
    });
}

#[test]
fn an_edit_the_restarted_game_refuses_keeps_nothing_until_played_again() {
    let mut first = Audio::new();
    let game = service(TOKEN);
    let mut session = connected(&mut first, &game);
    let first_run = runtime_of(&session);
    play(&mut session, "bus Music", "-6.5");

    let mut restarted = Audio::new();
    let before = restarted.volume("Music");
    run_until(&mut session, &mut restarted, &game, "the refusal", |session| {
        session.notes_text().contains("restarted before")
    });
    assert!(session.changes().is_empty());
    assert_eq!(restarted.volume("Music"), before);

    run_until(&mut session, &mut restarted, &game, "the new run reports", |session| {
        session.observation().unwrap().runtime != first_run
    });
    play(&mut session, "bus Music", "-6.5");
    run_until(&mut session, &mut restarted, &game, "it is kept", |session| {
        session.changes().len() == 1
    });
    assert_eq!(session.changes()[0].runtime, runtime_of(&session));
    assert!((restarted.volume("Music") - db_to_linear(-6.5)).abs() < 1e-3);
}

#[test]
fn discarding_a_row_lets_go_of_that_row_alone() {
    let mut audio = Audio::new();
    let game = service(TOKEN);
    let mut session = connected(&mut audio, &game);
    play(&mut session, "bus Music", "-6.5");
    play(&mut session, "bus Return", "-1");
    run_until(&mut session, &mut audio, &game, "both are kept", |session| {
        session.changes().len() == 2
    });
    let second = session.changes()[1].clone();

    session.discard(&[0]);
    assert_eq!(session.changes(), std::slice::from_ref(&second));
    // A row past the end names nothing.
    session.discard(&[1]);
    assert_eq!(session.changes(), std::slice::from_ref(&second));
    session.discard(&[0]);
    assert!(session.changes().is_empty());
}
