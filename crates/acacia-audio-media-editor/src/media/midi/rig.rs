//! What the MIDI Sampler window's thread holds: at most one sampler playing on
//! its own engine, which the runtime's bank, file parser and synthesis fill.
//!
//! Only `MidiCommand::Load` takes the output, and whatever ends the audition
//! lets go of its notes first, so nothing hangs on after the window has gone.

use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::AudioMixerInternal as _;
use acacia_audio_event_model::schema::midi_sampler::MidiSamplerDocument;
use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    Audio, AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioMixer, AudioMixerSettings, AudioPlayOptions,
    AudioPlaybackState, AudioVoiceId, MidiBankOptions, MidiDevices, MidiFile, MidiFileOptions, MidiFileTimeline,
    MidiInput, MidiInputOptions, MidiMessage, MidiPortInfo, MidiSampleBank, MidiSamplerMonitor, MidiSamplerStatus,
    engine::AudioState,
};
use acacia_audio_codec::stream::source::StreamSource;

use crate::media::worker::{Rig, Worker};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::output::{PreviewOutput, codec_of};

const GAME_HAS_OUTPUT: &str = "The sampler waits while the game plays.";
const BANK: &str = "midi-sampler";
/// The longest sample a bank decodes.
const MOST_SAMPLE_FRAMES: u64 = 1 << 24;
const BLOCK: usize = 256;
/// How long closing lets released notes finish. A longer release is cut.
const RELEASE_WAIT: Duration = Duration::from_millis(250);
const CHANNELS: u8 = 16;
const CONTROL_CHANGE: u8 = 0xb0;
const SUSTAIN: u8 = 64;
const SOSTENUTO: u8 = 66;
const ALL_NOTES_OFF: u8 = 123;

/// A document and everything it refers to, as files, for the thread to read.
#[derive(Debug, Clone)]
pub(super) struct MidiLoad {
    pub document: MidiSamplerDocument,
    pub samples: Vec<PathBuf>,
    pub midi_file: Option<PathBuf>,
    /// The text of the project's mixer settings, or nothing for the default.
    pub mixer: String,
}

#[derive(Debug, Clone)]
pub(super) enum MidiCommand {
    /// Play the document, in place of whatever plays now.
    Load {
        load: Box<MidiLoad>,
        output: PreviewOutput,
    },
    /// One complete MIDI message, now.
    Send(Vec<u8>),
    Close,
    /// Look for the MIDI inputs again.
    Refresh,
    /// Send what comes in on this port to the sampler.
    Route(String),
    Unroute,
    /// Render the document with no device, on an engine of its own.
    Render {
        load: Box<MidiLoad>,
        plan: RenderPlan,
    },
}

#[derive(Debug, Clone, Default)]
pub struct MidiStatus {
    pub audition: Option<AuditionStatus>,
    pub inputs: Vec<MidiPortInfo>,
    /// Why the inputs could not be listed.
    pub inputs_note: String,
    pub rendered: Option<MidiRender>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct AuditionStatus {
    pub sampler: MidiSamplerStatus,
    pub bus: String,
    pub samples: usize,
    pub instruments: usize,
    pub decoded_bytes: u64,
    /// The name of the port routed to the sampler.
    pub routed: Option<String>,
}

/// How long to render, and the messages to send on the way, by the second.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct RenderPlan {
    pub seconds: f64,
    pub messages: Vec<(f64, Vec<u8>)>,
}

/// What an offline render came to.
#[derive(Debug, Clone, PartialEq)]
pub struct MidiRender {
    pub frames: u64,
    pub peak: f32,
    /// Of the bits of every sample: equal renders have equal digests.
    pub digest: u64,
}

/// A sampler playing on an engine of its own.
struct Audition {
    app: App,
    voice: AudioVoiceId,
    monitor: MidiSamplerMonitor,
    manual: bool,
    rendered_at: Instant,
    bus: String,
    bank: MidiSampleBank,
    input: Option<MidiInput>,
}

fn described(error: impl ToString) -> String {
    error.to_string()
}

impl Audition {
    fn start(load: &MidiLoad, output: PreviewOutput) -> Result<Self, String> {
        let document = &load.document;
        if load.samples.is_empty() {
            return Err("Add a sample first.".to_owned());
        }
        let config = if load.mixer.trim().is_empty() {
            AudioMixerSettings::default()
        } else {
            load_mixer(&load.mixer).map_err(|error| error.to_string())?
        };
        let mut app = output.engine(config);
        output.open(&mut app).map_err(|error| format!("No sound: {error}"))?;
        let bus = app
            .world
            .resource::<AudioMixer>()
            .find_bus(&document.bus)
            .ok_or_else(|| format!("The mixer has no bus '{}'.", document.bus))?;
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        let bank = load_bank(state, load)?;
        let timeline = load_timeline(state, load)?;
        let voice = state
            .play_midi(
                &bank,
                timeline.as_ref(),
                document.sampler,
                &AudioPlayOptions {
                    bus,
                    ..AudioPlayOptions::default()
                },
            )
            .map_err(described)?;
        let monitor = state.midi_sampler_monitor(voice).map_err(described)?;
        Ok(Self {
            app,
            voice,
            monitor,
            manual: output == PreviewOutput::Manual,
            rendered_at: Instant::now(),
            bus: document.bus.clone(),
            bank,
            input: None,
        })
    }

    fn send(&self, bytes: &[u8]) -> Result<(), String> {
        let audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        let message = MidiMessage::new(bytes).map_err(described)?;
        let at = state.clock_handle().current_samples();
        state.send_midi(self.voice, message, at).map_err(described)
    }

    fn render(&mut self, frames: usize) -> Result<Vec<f32>, String> {
        let output = AudioState::of(&self.app.world.resource::<Audio>())
            .render(frames)
            .map_err(described)?;
        self.app.update();
        Ok(output)
    }

    /// Run the engine's frame, and carry over what came in from a MIDI port.
    /// Whether the sampler is still going.
    fn pump(&mut self) -> Result<bool, String> {
        if self.manual {
            let rate = AudioState::of(&self.app.world.resource::<Audio>())
                .clock_handle()
                .sample_rate();
            let frames = (self.rendered_at.elapsed().as_secs_f64() * f64::from(rate)) as usize;
            self.rendered_at = Instant::now();
            self.render(frames)?;
        } else {
            self.app.update();
        }
        let audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        if let Some(input) = &mut self.input {
            while let Some(event) = input.poll() {
                let at = state.clock_handle().current_samples();
                state.send_midi(self.voice, event.message, at).map_err(described)?;
            }
        }
        Ok(state.voice_state(self.voice) != AudioPlaybackState::Invalid)
    }

    /// Let go of every note on every channel, whatever the pedals say, and give
    /// them a moment to finish.
    fn release(&mut self) {
        for channel in 0..CHANNELS {
            for controller in [SUSTAIN, SOSTENUTO, ALL_NOTES_OFF] {
                let _ = self.send(&[CONTROL_CHANGE | channel, controller, 0]);
            }
        }
        if self.manual {
            let rate = AudioState::of(&self.app.world.resource::<Audio>())
                .clock_handle()
                .sample_rate();
            let blocks = RELEASE_WAIT.as_secs_f64() * f64::from(rate) / BLOCK as f64;
            for _ in 0..blocks.ceil() as usize {
                if self.render(BLOCK).is_err() || self.monitor.read().active_notes == 0 {
                    return;
                }
            }
            return;
        }
        let deadline = Instant::now() + RELEASE_WAIT;
        while self.monitor.read().active_notes > 0 && Instant::now() < deadline {
            self.app.update();
            sleep(Duration::from_millis(5));
        }
    }

    fn status(&self) -> AuditionStatus {
        AuditionStatus {
            sampler: self.monitor.read(),
            bus: self.bus.clone(),
            samples: acacia_audio::engine::bank_samples(&self.bank).len(),
            instruments: acacia_audio::engine::bank_instruments(&self.bank).len(),
            decoded_bytes: self.bank.info().decoded_bytes,
            routed: self.input.as_ref().map(|input| input.port().name.clone()),
        }
    }
}

impl Drop for Audition {
    fn drop(&mut self) {
        if let Some(input) = &mut self.input {
            input.close();
        }
        self.release();
    }
}

/// Every sample of the document, decoded, in a bank the runtime has checked.
fn load_bank(state: &AudioState, load: &MidiLoad) -> Result<MidiSampleBank, String> {
    let banks = state.banks();
    let bank = banks.create(BANK).map_err(described)?;
    let mut clips: Vec<AudioClip> = Vec::with_capacity(load.samples.len());
    for (index, file) in load.samples.iter().enumerate() {
        let name = format!("sample-{index}");
        let refused = |error: String| format!("Sample {index}, {}: {error}", file.display());
        let codec = codec_of(file).map_err(|error| refused(error.to_string()))?;
        banks
            .load_clip(
                bank,
                &name,
                StreamSource::Path(Arc::from(file.as_path())),
                AudioBankLoadOptions {
                    codec,
                    load_type: AudioClipLoadType::Buffer,
                    max_frames: MOST_SAMPLE_FRAMES,
                },
            )
            .map_err(|error| refused(error.to_string()))?;
        let clip = banks
            .asset::<AudioClip>(bank, &name)
            .map_err(|error| refused(error.to_string()))?
            .get()
            .ok_or_else(|| refused("it loaded but holds no sound".to_owned()))?;
        clips.push((*clip).clone());
    }
    MidiSampleBank::new(
        &state.memory(),
        clips,
        load.document.instruments.clone(),
        MidiBankOptions::default(),
    )
    .map_err(described)
}

fn load_timeline(state: &AudioState, load: &MidiLoad) -> Result<Option<MidiFileTimeline>, String> {
    let Some(file) = &load.midi_file else {
        return Ok(None);
    };
    let refused = |error: String| format!("MIDI file {}: {error}", file.display());
    let bytes = fs::read(file).map_err(|error| refused(error.to_string()))?;
    let timeline = MidiFile::parse(&state.memory(), &bytes, MidiFileOptions::default())
        .and_then(|parsed| parsed.create_timeline(load.document.sequence, state.clock_handle().sample_rate()))
        .map_err(|error| refused(error.to_string()))?;
    Ok(Some(timeline))
}

/// Render the document with no device. The same document and plan come to the
/// same samples, every time. The frames, and the samples interleaved.
pub(super) fn render_offline(load: &MidiLoad, plan: &RenderPlan) -> Result<(u64, Vec<f32>), String> {
    let mut audition = Audition::start(load, PreviewOutput::Manual)?;
    let rate = {
        let audio = audition.app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        let rate = f64::from(state.clock_handle().sample_rate());
        for (seconds, bytes) in &plan.messages {
            let message = MidiMessage::new(bytes).map_err(described)?;
            state
                .send_midi(audition.voice, message, (seconds * rate) as u64)
                .map_err(described)?;
        }
        rate
    };
    let frames = (plan.seconds * rate) as u64;
    let mut samples = Vec::new();
    let mut remaining = frames;
    while remaining > 0 {
        let block = remaining.min(BLOCK as u64);
        samples.extend(audition.render(block as usize)?);
        remaining -= block;
    }
    Ok((frames, samples))
}

fn summarize(frames: u64, samples: &[f32]) -> MidiRender {
    let mut digest = DefaultHasher::new();
    let mut peak = 0.0_f32;
    for sample in samples {
        digest.write_u32(sample.to_bits());
        peak = peak.max(sample.abs());
    }
    MidiRender {
        frames,
        peak,
        digest: digest.finish(),
    }
}

pub(super) struct MidiRig {
    playing: Arc<AtomicBool>,
    audition: Option<Audition>,
    inputs: Vec<MidiPortInfo>,
    inputs_note: String,
    rendered: Option<MidiRender>,
    message: String,
}

impl MidiRig {
    pub(super) fn new(playing: Arc<AtomicBool>) -> Self {
        Self {
            playing,
            audition: None,
            inputs: Vec::new(),
            inputs_note: String::new(),
            rendered: None,
            message: String::new(),
        }
    }

    fn load(&mut self, load: &MidiLoad, output: PreviewOutput) {
        self.audition = None;
        if self.playing.load(Ordering::Acquire) {
            self.message = GAME_HAS_OUTPUT.to_owned();
            return;
        }
        match Audition::start(load, output) {
            Ok(audition) => self.audition = Some(audition),
            Err(error) => self.message = error,
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        let Some(audition) = &self.audition else {
            self.message = "Load the sampler first.".to_owned();
            return;
        };
        if let Err(error) = audition.send(bytes) {
            self.message = error;
        }
    }

    fn refresh(&mut self) {
        match MidiDevices::inputs() {
            Ok(inputs) => {
                self.inputs = inputs;
                self.inputs_note.clear();
            }
            Err(error) => {
                self.inputs.clear();
                self.inputs_note = error.to_string();
            }
        }
    }

    fn route(&mut self, port: &str) {
        let Some(audition) = &mut self.audition else {
            self.message = "Load the sampler first.".to_owned();
            return;
        };
        let audio = audition.app.world.resource::<Audio>();
        match MidiInput::open(AudioState::of(&audio), port, MidiInputOptions::default()) {
            Ok(input) => audition.input = Some(input),
            Err(error) => self.message = format!("MIDI input '{port}': {error}"),
        }
    }

    fn render(&mut self, load: &MidiLoad, plan: &RenderPlan) {
        self.rendered = None;
        match render_offline(load, plan) {
            Ok((frames, samples)) => self.rendered = Some(summarize(frames, &samples)),
            Err(error) => self.message = error,
        }
    }

    /// Render by hand and run the frame the render asks for, for a test that
    /// reads what comes out.
    #[cfg(any(test, feature = "benchmarks"))]
    pub(super) fn render_now(&mut self, frames: usize) -> Vec<f32> {
        self.audition
            .as_mut()
            .expect("an audition to render")
            .render(frames)
            .unwrap()
    }

    #[cfg(test)]
    pub(super) fn app(&mut self) -> &mut App {
        &mut self.audition.as_mut().expect("an audition").app
    }

    #[cfg(any(test, feature = "benchmarks"))]
    pub(super) fn monitor(&self) -> MidiSamplerMonitor {
        self.audition.as_ref().expect("an audition").monitor.clone()
    }
}

impl Rig for MidiRig {
    type Command = MidiCommand;
    type Status = MidiStatus;

    fn handle(&mut self, command: MidiCommand) {
        self.message.clear();
        match command {
            MidiCommand::Load { load, output } => self.load(&load, output),
            MidiCommand::Send(bytes) => self.send(&bytes),
            MidiCommand::Close => self.audition = None,
            MidiCommand::Refresh => self.refresh(),
            MidiCommand::Route(port) => self.route(&port),
            MidiCommand::Unroute => {
                if let Some(audition) = &mut self.audition {
                    audition.input = None;
                }
            }
            MidiCommand::Render { load, plan } => self.render(&load, &plan),
        }
    }

    fn tick(&mut self) {
        let Some(audition) = &mut self.audition else {
            return;
        };
        if self.playing.load(Ordering::Acquire) {
            self.audition = None;
            self.message = GAME_HAS_OUTPUT.to_owned();
            return;
        }
        match audition.pump() {
            Ok(true) => {}
            Ok(false) => {
                self.audition = None;
                self.message = "The sampler has finished.".to_owned();
            }
            Err(error) => {
                self.audition = None;
                self.message = error;
            }
        }
    }

    fn status(&self) -> MidiStatus {
        MidiStatus {
            audition: self.audition.as_ref().map(Audition::status),
            inputs: self.inputs.clone(),
            inputs_note: self.inputs_note.clone(),
            rendered: self.rendered.clone(),
            message: self.message.clone(),
        }
    }

    fn holds(&self) -> bool {
        self.audition.is_some()
    }
}

/// The thread that holds a rig, for as long as the window is open.
pub(super) fn spawn_sampler(playing: Arc<AtomicBool>) -> Result<Worker<MidiRig>, String> {
    Worker::spawn("acacia-audio-midi", move || MidiRig::new(playing))
}
