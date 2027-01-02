//! A game for a view to read: real audio, a real service, a real socket. And a
//! scripted link, for what a game cannot be asked to do on cue.

use acacia_audio::engine::AudioClipInternal;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    Audio, AudioClip, AudioCommandCapture, AudioCommandCaptureOptions, AudioError, AudioFade, AudioInspection,
    AudioLiveCaptureHost, AudioLiveCaptureResource, AudioLiveEdit, AudioMixer, AudioMixerSettings, AudioPlayOptions,
    AudioPlugin, AudioVoiceId, engine::AudioMixerInternal as _, engine::AudioState,
};
use acacia_inspection::{InspectToken, PlaySessionId, RemoteInspectConfig, RemoteInspectionServer};
use acacia_loader::AssetLoaderPlugin;

use acacia_audio_session_editor::live::{LiveClient, LiveCommandState, LiveObservation, LiveOptions, LiveStatus};

use super::{LiveSource, LiveSourceError};

pub const RATE: usize = 48_000;
/// A frame of the game's render, at a tenth of a second to the frame so readings
/// come quickly.
const FRAME: usize = RATE / 10;
const TOKEN_HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
/// The most a test waits for the game and the client to agree.
const PATIENCE: Duration = Duration::from_secs(20);

fn token() -> InspectToken {
    InspectToken::from_hex(TOKEN_HEX).unwrap()
}

type CaptureState = (Arc<AtomicBool>, Arc<Mutex<Vec<f32>>>);

pub struct Game {
    app: App,
    pub state: AudioState,
    pub mixer: AudioMixer,
    server: RemoteInspectionServer,
    frame_count: u64,
    voices: Vec<AudioVoiceId>,
    capturing: Option<CaptureState>,
    played: Vec<f32>,
}

/// Keeps captures as Play does, on the frame, and what was played meanwhile.
struct Captures {
    directory: PathBuf,
    options: AudioCommandCaptureOptions,
    running: Option<AudioCommandCapture>,
    written: u32,
    active: Arc<AtomicBool>,
    played: Arc<Mutex<Vec<f32>>>,
}

impl AudioLiveCaptureHost for Captures {
    fn start(&mut self, audio: &AudioState) -> Result<(), AudioError> {
        self.running = Some(audio.capture_commands(self.options)?);
        self.played.lock().unwrap().clear();
        self.active.store(true, Ordering::Release);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), AudioError> {
        let capture = self.running.take().ok_or(AudioError::InvalidParameter {
            name: "live update",
            reason: "no capture is running",
        })?;
        self.active.store(false, Ordering::Release);
        capture.stop();
        std::fs::create_dir_all(&self.directory).unwrap();
        self.written += 1;
        std::fs::write(
            self.directory.join(format!("play-{:04}.json", self.written)),
            serde_json::to_vec(&capture.snapshot()).unwrap(),
        )
        .unwrap();
        Ok(())
    }
}

impl Game {
    pub fn start() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        let state = AudioState::from_audio(app.world.remove_resource::<Audio>().unwrap());
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let server = RemoteInspectionServer::bind_from_world(
            RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token()),
            PlaySessionId::fresh(),
            &app.world,
        )
        .unwrap();
        Self {
            app,
            state,
            mixer,
            server,
            frame_count: 0,
            voices: Vec::new(),
            capturing: None,
            played: Vec::new(),
        }
    }

    /// Answer capture edits, keeping the logs where the project's are read from.
    pub fn keep_captures(&mut self, project: &Path, options: AudioCommandCaptureOptions) {
        let active = Arc::new(AtomicBool::new(false));
        let played = Arc::new(Mutex::new(Vec::new()));
        self.app.world.insert_resource(AudioLiveCaptureResource::new(Captures {
            directory: crate::live::views::recording::captures_dir(project),
            options,
            running: None,
            written: 0,
            active: Arc::clone(&active),
            played: Arc::clone(&played),
        }));
        self.capturing = Some((active, played));
    }

    /// What the game played through its last capture.
    pub fn captured_sound(&self) -> &[f32] {
        &self.played
    }

    pub fn client(&self) -> LiveClient {
        LiveClient::connect(
            self.server.endpoint(),
            token(),
            LiveOptions {
                inspect_every: Duration::from_millis(20),
                stall_after: Duration::from_secs(10),
                give_up_after: Duration::from_secs(60),
                retry_every: Duration::from_millis(20),
            },
        )
        .unwrap()
    }

    /// A centered, looping sine whose loop lands on a whole cycle.
    pub fn tone(&mut self, hz: f32, level: f32) -> AudioVoiceId {
        self.play_looping(sine(hz, level, RATE / 5).into())
    }

    /// A centered, looping constant, whose readings are the level itself.
    pub fn hold(&mut self, level: f32) -> AudioVoiceId {
        self.play_looping(vec![level; RATE / 5].into())
    }

    fn play_looping(&mut self, samples: Arc<[f32]>) -> AudioVoiceId {
        let frames = samples.len();
        let clip = AudioClip::buffered(samples, RATE as u32, 1, frames as u64, frames as f64 / RATE as f64);
        let options = AudioPlayOptions {
            looping: true,
            ..Default::default()
        };
        let voice = self.state.play(&clip, &options).unwrap();
        self.voices.push(voice);
        voice
    }

    /// Stop every tone.
    pub fn silence(&mut self) {
        for voice in std::mem::take(&mut self.voices) {
            self.state.stop(voice, AudioFade::IMMEDIATE).unwrap();
        }
    }

    /// One frame of the game: its sound, then its remote inspection server.
    pub fn frame(&mut self) {
        let sound = self.state.render(FRAME).unwrap();
        if let Some((active, played)) = &self.capturing
            && active.load(Ordering::Acquire)
        {
            played.lock().unwrap().extend_from_slice(&sound);
        }
        self.state.reconcile_voices();
        self.frame_count += 1;
        let state = std::mem::replace(&mut self.state, {
            let (tx, _) = crossbeam_channel::bounded(1);
            AudioState::new(tx, &AudioMixerSettings::default())
        });
        let config = AudioMixerSettings::default();
        let placeholder_mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
        let mixer = std::mem::replace(&mut self.mixer, placeholder_mixer);
        self.app.world.insert_resource(state.into_audio());
        self.app.world.insert_resource(mixer);
        self.server.drain(&mut self.app.world, self.frame_count);
        self.state = AudioState::from_audio(self.app.world.remove_resource::<Audio>().unwrap());
        self.mixer = self.app.world.remove_resource::<AudioMixer>().unwrap();
        if let Some((_, played)) = &self.capturing {
            self.played = played.lock().unwrap().clone();
        }
    }

    /// Run the game and the client until `done`.
    pub fn drive(&mut self, client: &mut LiveClient, what: &str, mut done: impl FnMut(&mut LiveClient) -> bool) {
        acacia_benchmark_support::wait_until(what, Some(PATIENCE), || {
            self.frame();
            client.update();
            if done(client) {
                return Some(());
            }

            None
        })
    }
}

pub fn sine(hz: f32, level: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|frame| level * (2.0 * PI * hz * frame as f32 / RATE as f32).sin())
        .collect()
}

/// A mono, 16 bit WAV file of the samples.
pub fn write_wav(path: &Path, samples: &[f32]) {
    let data = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&(RATE as u32).to_le_bytes());
    bytes.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&((sample * 32_767.0) as i16).to_le_bytes());
    }
    std::fs::File::create(path).unwrap().write_all(&bytes).unwrap();
}

/// What a silent game inspects as, to change for a test.
pub fn inspection() -> AudioInspection {
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let state = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    AudioInspection::capture(&state, &mixer, None, None)
}

pub fn observation(sequence: u64, runtime: u64, snapshot: AudioInspection) -> Arc<LiveObservation> {
    Arc::new(LiveObservation {
        sequence,
        runtime,
        received_at: Instant::now(),
        snapshot: Box::new(snapshot),
    })
}

/// A link that does as a test says.
#[derive(Default)]
pub struct Scripted {
    pub status: Option<LiveStatus>,
    pub observation: Option<Arc<LiveObservation>>,
    /// Every edit sent, in its wire form.
    pub sent: Vec<serde_json::Value>,
    pub commands: HashMap<u64, LiveCommandState>,
}

impl Scripted {
    /// Every edit sent so far took effect in the observation `sequence`.
    pub fn observe_all(&mut self, sequence: u64) {
        for state in self.commands.values_mut() {
            *state = LiveCommandState::Observed {
                result: acacia_audio::AudioLiveEditResult::Accepted,
                sequence,
            };
        }
    }

    /// The operations of the edits sent, in order.
    pub fn operations(&self) -> Vec<&str> {
        self.sent
            .iter()
            .map(|edit| edit["edit"]["operation"].as_str().unwrap())
            .collect()
    }
}

impl LiveSource for Scripted {
    type CommandId = u64;

    fn status(&self) -> Option<LiveStatus> {
        self.status.clone()
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        self.observation.clone()
    }

    fn send(&mut self, edit: AudioLiveEdit) -> Result<Self::CommandId, LiveSourceError> {
        self.sent.push(serde_json::to_value(&edit).unwrap());
        let id = self.sent.len() as u64;
        self.commands.insert(id, LiveCommandState::Pending);
        Ok(id)
    }

    fn command(&self, id: Self::CommandId) -> Option<LiveCommandState> {
        self.commands.get(&id).cloned()
    }
}
