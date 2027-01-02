//! A game this editor did not start: real audio and an authenticated
//! `RemoteInspectionServer` at an address the window is told, polled from
//! this thread as the game's frames would.

use acacia_audio::engine::AudioClipInternal;
use std::net::SocketAddr;
use std::sync::Arc;

use acacia_audio::{
    Audio, AudioClip, AudioEventDefinition, AudioEventId, AudioEvents, AudioInspection, AudioMixer, AudioPlayOptions,
    AudioPlugin, AudioVoiceId, engine::AudioState,
};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::parse_document;
use acacia_inspection::{InspectToken, PlaySessionId, RemoteInspectConfig, RemoteInspectionServer};

use crate::*;

const RATE: usize = 48_000;

/// One run of the game's audio.
struct Run {
    app: App,
    frame_count: u64,
}

impl Run {
    fn new(authored: &str) -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(load_mixer(authored).unwrap());
        app.add_plugin(AudioPlugin::without_output());
        Self { app, frame_count: 0 }
    }
}

pub(super) struct Game {
    authored: String,
    token: InspectToken,
    run: Run,
    server: Option<RemoteInspectionServer>,
}

fn bind(address: Option<SocketAddr>, token: InspectToken) -> RemoteInspectionServer {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    RemoteInspectionServer::bind_from_world(
        RemoteInspectConfig::new(address.unwrap_or_else(|| "127.0.0.1:0".parse().unwrap()), token),
        PlaySessionId::fresh(),
        &app.world,
    )
    .unwrap()
}

impl Game {
    pub(super) fn start(authored: &str, token_hex: &str) -> Self {
        let token = InspectToken::from_hex(token_hex).unwrap();
        Self {
            authored: authored.to_owned(),
            token: token.clone(),
            run: Run::new(authored),
            server: Some(bind(None, token)),
        }
    }

    pub(super) fn address(&self) -> SocketAddr {
        self.server.as_ref().unwrap().local_addr()
    }

    /// The process ends and starts again: everything goes, the address stays.
    pub(super) fn restart(&mut self) {
        let address = self.address();
        self.server = None;
        self.server = Some(bind(Some(address), self.token.clone()));
        self.run = Run::new(&self.authored);
    }

    /// The server stays up while the audio it serves starts over, as when the
    /// game reloads its audio between one request and the next.
    pub(super) fn reload_audio(&mut self) {
        self.run = Run::new(&self.authored);
    }

    /// A tenth of a second of the game: its sound, then its inspection server.
    pub(super) fn frame(&mut self) {
        let run = &mut self.run;
        {
            let mut audio = run.app.world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            state.render(RATE / 10).unwrap();
            state.reconcile_voices();
        }
        run.frame_count += 1;
        if let Some(server) = &self.server {
            server.drain(&mut run.app.world, run.frame_count);
        }
    }

    pub(super) fn volume(&self, bus: &str) -> f32 {
        let world = &self.run.app.world;
        let state_audio = world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        let mixer = world.resource::<AudioMixer>();
        let events = world.resource::<AudioEvents>();
        let mix = AudioInspection::capture(state, &mixer, Some(&events), None);
        mix.buses.iter().find(|held| held.path == bus).unwrap().volume
    }

    /// A looping voice.
    pub(super) fn voice(&mut self) -> AudioVoiceId {
        let frames = RATE / 5;
        let samples: Arc<[f32]> = vec![0.25; frames].into();
        let seconds = frames as f64 / RATE as f64;
        let clip = AudioClip::buffered(samples, RATE as u32, 1, frames as u64, seconds);
        let options = AudioPlayOptions {
            looping: true,
            ..Default::default()
        };
        AudioState::of_mut(&mut self.run.app.world.resource_mut::<Audio>())
            .play(&clip, &options)
            .unwrap()
    }

    /// An instance of the event a document declares.
    pub(super) fn event(&mut self, document: &str) -> AudioEventId {
        let definition: AudioEventDefinition = parse_document(document).unwrap();
        self.run
            .app
            .world
            .resource_mut::<AudioEvents>()
            .create(Arc::new(definition))
            .unwrap()
    }
}
