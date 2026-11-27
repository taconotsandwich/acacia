//! A game this editor did not start: real audio and a real service at an address
//! the window is told, polled from this thread as the game's frames would.

use std::net::SocketAddr;
use std::sync::Arc;

use acacia_audio::{
    AudioClip, AudioEventDefinition, AudioEventId, AudioEvents, AudioInspection, AudioLiveContext,
    AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer, AudioPlugin, AudioState, PlayOptions,
    VoiceId,
};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::parse_document;

use crate::*;

const RATE: usize = 48_000;

/// One run of the game's audio.
struct Run {
    state: AudioState,
    mixer: AudioMixer,
    events: AudioEvents,
    _app: App,
}

impl Run {
    fn new(authored: &str) -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(load_mixer(authored).unwrap());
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
}

pub(super) struct Game {
    authored: String,
    token: String,
    run: Run,
    service: Option<AudioLiveUpdate>,
}

fn bind(address: Option<SocketAddr>, token: &str) -> AudioLiveUpdate {
    let defaults = AudioLiveUpdateOptions::default();
    AudioLiveUpdate::bind(AudioLiveUpdateOptions {
        address: address.unwrap_or(defaults.address),
        token: token.to_owned(),
        ..defaults
    })
    .unwrap()
}

impl Game {
    pub(super) fn start(authored: &str, token: &str) -> Self {
        Self {
            authored: authored.to_owned(),
            token: token.to_owned(),
            run: Run::new(authored),
            service: Some(bind(None, token)),
        }
    }

    pub(super) fn address(&self) -> SocketAddr {
        self.service.as_ref().unwrap().status().address
    }

    /// The process ends and starts again: everything goes, the address stays.
    pub(super) fn restart(&mut self) {
        let address = self.address();
        self.service = None;
        self.service = Some(bind(Some(address), &self.token));
        self.run = Run::new(&self.authored);
    }

    /// The service stays up while the audio it serves starts over, as when the
    /// game reloads its audio between one request and the next.
    pub(super) fn reload_audio(&mut self) {
        self.run = Run::new(&self.authored);
    }

    /// A tenth of a second of the game: its sound, then its service.
    pub(super) fn frame(&mut self) {
        let run = &mut self.run;
        run.state.render(RATE / 10).unwrap();
        run.state.reconcile_voices();
        let mut context = AudioLiveContext {
            audio: &mut run.state,
            mixer: &mut run.mixer,
            events: Some(&mut run.events),
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        self.service.as_mut().unwrap().poll(&mut context).unwrap();
    }

    pub(super) fn volume(&self, bus: &str) -> f32 {
        let run = &self.run;
        let mix = AudioInspection::capture(&run.state, &run.mixer, Some(&run.events), None);
        mix.buses
            .iter()
            .find(|held| held.path == bus)
            .unwrap()
            .volume
    }

    /// A looping voice.
    pub(super) fn voice(&mut self) -> VoiceId {
        let frames = RATE / 5;
        let samples: Arc<[f32]> = vec![0.25; frames].into();
        let seconds = frames as f64 / RATE as f64;
        let clip = AudioClip::buffered(samples, RATE as u32, 1, frames as u64, seconds);
        let options = PlayOptions {
            looping: true,
            ..Default::default()
        };
        self.run.state.play(&clip, &options).unwrap()
    }

    /// An instance of the event a document declares.
    pub(super) fn event(&mut self, document: &str) -> AudioEventId {
        let definition: AudioEventDefinition = parse_document(document).unwrap();
        self.run.events.create(Arc::new(definition)).unwrap()
    }
}
