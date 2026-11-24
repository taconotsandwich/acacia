//! One clip in the preview's hands: what the Clip Audition window asks of it,
//! what it answers with, and the audio engine that plays it.
//!
//! An engine lives exactly as long as one audition. Dropping it stops the
//! voice, frees the clip and closes the device, so an idle preview holds none
//! of them.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use acacia_app::App;
use acacia_audio::{
    AudioBackend, AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioCodec, AudioConfig,
    AudioInspection, AudioMixer, AudioOutputMode, AudioPlugin, AudioState, PlayOptions,
    TimeStretchOptions, VoiceId, VoiceState, switch_audio_output_mode,
};
use acacia_audio_codec::stream::source::StreamSource;
use acacia_loader::AssetLoaderPlugin;

/// The most frames to scan for the length of a stream that does not say.
const SCAN_FRAMES: u64 = u32::MAX as u64;

const BANK: &str = "preview";
const CLIP: &str = "clip";

/// What previews render to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewOutput {
    /// The system's output device, held only while a voice plays.
    #[default]
    Device,
    /// No device: the engine renders at the pace of one and drops the result.
    Manual,
    /// A device this platform cannot open, standing in for a host with none.
    Unavailable,
}

impl PreviewOutput {
    /// An engine with the mixer of `config`, holding no device yet.
    pub(crate) fn engine(self, config: AudioConfig) -> App {
        let output_backend =
            (self == Self::Unavailable).then_some(if cfg!(target_os = "windows") {
                AudioBackend::CoreAudio
            } else {
                AudioBackend::Wasapi
            });
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(AudioConfig {
            output_backend,
            ..config
        });
        app.add_plugin(AudioPlugin::without_output());
        app
    }

    /// Take the device, where this output has one.
    pub(crate) fn open(self, app: &mut App) -> Result<(), acacia_audio::AudioError> {
        if self != Self::Manual {
            switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime)?;
        }
        Ok(())
    }
}

/// What the Clip Audition window can ask of the clip the preview has open.
#[derive(Clone, Debug, PartialEq)]
pub enum Audition {
    /// Start from the current place, or carry on after a pause.
    Play,
    Pause,
    /// Let go of the voice and go back to the start.
    Stop,
    /// Move to this many seconds from the start of the clip.
    Seek(f32),
    /// Loop these seconds of the clip, or stop looping.
    Loop(Option<Range<f32>>),
    Rate(f32),
    Stretch(TimeStretchOptions),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transport {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// The clip the preview has open.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditionClip {
    /// The preview that opened it, which a reimport replaces.
    pub request: u64,
    /// Its project path.
    pub path: String,
    pub file: PathBuf,
    /// The source format, by the name of its extension.
    pub format: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration: f64,
}

impl AuditionClip {
    /// The source frames of these seconds, cut off at the end of the clip.
    fn frames_of(&self, seconds: &Range<f32>) -> Range<u64> {
        let frame = |seconds: f32| {
            ((f64::from(seconds) * f64::from(self.sample_rate)).round() as u64).min(self.frames)
        };
        frame(seconds.start)..frame(seconds.end)
    }

    fn describe(&self) -> String {
        format!(
            "{:.2} s, {} Hz, {} channel{}",
            self.duration,
            self.sample_rate,
            self.channels,
            if self.channels == 1 { "" } else { "s" },
        )
    }
}

/// What the next voice starts with, and what a running one has been told.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditionSettings {
    /// Seconds from the start of the clip the next voice starts at.
    pub start: f32,
    pub looped: Option<Range<f32>>,
    pub rate: f32,
    pub stretch: TimeStretchOptions,
}

impl Default for AuditionSettings {
    fn default() -> Self {
        Self {
            start: 0.0,
            looped: None,
            rate: 1.0,
            stretch: TimeStretchOptions::default(),
        }
    }
}

/// What the Clip Audition window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuditionStatus {
    pub clip: Option<AuditionClip>,
    pub transport: Transport,
    /// Seconds from the start of the clip.
    pub position: f64,
    pub settings: AuditionSettings,
    /// Why the last thing asked of the clip did not happen.
    pub message: String,
}

/// The clip open in a preview, between one voice and the next.
pub(super) struct Selected {
    pub(super) clip: AuditionClip,
    pub(super) output: PreviewOutput,
    pub(super) settings: AuditionSettings,
    pub(super) message: String,
}

impl Selected {
    pub(super) fn new(clip: AuditionClip, output: PreviewOutput) -> Self {
        Self {
            clip,
            output,
            settings: AuditionSettings::default(),
            message: String::new(),
        }
    }

    /// The panel's line about the clip.
    pub(super) fn detail(&self) -> String {
        self.clip.describe()
    }

    /// Change what the voice does, when there is one, and what the next starts
    /// with, in that order, so that a refused change is not remembered.
    pub(super) fn change(
        &mut self,
        change: Audition,
        mut engine: Option<&mut Engine>,
    ) -> Result<(), String> {
        match change {
            Audition::Pause => {
                if let Some(engine) = engine {
                    engine.pause()?;
                }
            }
            Audition::Seek(seconds) => {
                self.move_to(seconds, engine)?;
            }
            Audition::Loop(seconds) => {
                let region = seconds.as_ref().map(|seconds| self.clip.frames_of(seconds));
                if region.as_ref().is_some_and(Range::is_empty) {
                    return Err("A loop has to end after it starts.".to_owned());
                }
                if let Some(engine) = engine.as_deref_mut() {
                    engine.set_loop(region)?;
                }
                // A voice past the region would never come back to it.
                let place = engine
                    .as_deref()
                    .map_or(self.settings.start, |engine| engine.position() as f32);
                let back = seconds
                    .as_ref()
                    .filter(|seconds| !seconds.contains(&place))
                    .map(|seconds| seconds.start);
                self.settings.looped = seconds;
                if let Some(start) = back {
                    self.move_to(start, engine)?;
                }
            }
            Audition::Rate(rate) => {
                if !(rate.is_finite() && rate > 0.0) {
                    return Err(format!("A playback rate of {rate} plays nothing."));
                }
                if let Some(engine) = engine {
                    engine.set_rate(rate)?;
                }
                self.settings.rate = rate;
            }
            Audition::Stretch(options) => {
                options.validate().map_err(|error| error.to_string())?;
                if let Some(engine) = engine {
                    engine.set_stretch(options)?;
                }
                self.settings.stretch = options;
            }
            Audition::Play | Audition::Stop => {}
        }
        Ok(())
    }

    fn move_to(&mut self, seconds: f32, engine: Option<&mut Engine>) -> Result<(), String> {
        if !seconds.is_finite() {
            return Err(format!("{seconds} is no place in the clip."));
        }
        let seconds = seconds.clamp(0.0, self.clip.duration as f32);
        if let Some(engine) = engine {
            engine.seek(seconds)?;
        }
        self.settings.start = seconds;
        Ok(())
    }
}

pub(super) enum Started {
    Playing(Box<Engine>),
    Silent { reason: String },
}

#[derive(Default)]
pub(super) struct Held {
    pub(super) voices: usize,
    pub(super) devices: usize,
    pub(super) loaded_clips: usize,
    pub(super) resident_bytes: u64,
}

/// One audition: its own audio engine, with one clip loaded and one voice.
pub(super) struct Engine {
    pub(super) request: u64,
    app: App,
    voice: VoiceId,
    manual: bool,
    rendered_at: Instant,
}

impl Engine {
    /// An engine with the clip loaded, playing nothing yet.
    fn load(file: &Path, output: PreviewOutput) -> Result<(App, Arc<AudioClip>), String> {
        let codec = codec_of(file)?;
        let app = output.engine(AudioConfig::default());

        let clip = {
            let state = app.world.resource::<AudioState>();
            let banks = state.banks();
            let bank = banks.create(BANK).map_err(|error| error.to_string())?;
            banks
                .load_clip(
                    bank,
                    CLIP,
                    StreamSource::Path(Arc::from(file)),
                    AudioBankLoadOptions {
                        codec,
                        load_type: AudioClipLoadType::Streaming,
                        max_frames: SCAN_FRAMES,
                    },
                )
                .map_err(|error| error.to_string())?;
            banks
                .asset::<AudioClip>(bank, CLIP)
                .map_err(|error| error.to_string())?
                .get()
                .ok_or_else(|| "The clip loaded but holds no sound.".to_owned())?
        };
        Ok((app, clip))
    }

    /// What the file holds, through the same load that would play it. Nothing
    /// stays behind: the engine goes as soon as the clip has answered.
    pub(super) fn describe(
        request: u64,
        file: &Path,
        path: &str,
        output: PreviewOutput,
    ) -> Result<AuditionClip, String> {
        let (_, clip) = Self::load(file, output)?;
        Ok(AuditionClip {
            request,
            path: path.to_owned(),
            file: file.to_owned(),
            format: file
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default()
                .to_ascii_uppercase(),
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            frames: clip.frames,
            duration: clip.duration,
        })
    }

    /// Play the clip as `selected` says, if there is an output to play it on.
    pub(super) fn start(selected: &Selected) -> Result<Started, String> {
        let file = &selected.clip.file;
        let (mut app, clip) = Self::load(file, selected.output)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        let manual = selected.output == PreviewOutput::Manual;
        if let Err(error) = selected.output.open(&mut app) {
            return Ok(Started::Silent {
                reason: error.to_string(),
            });
        }
        let settings = &selected.settings;
        let voice = app
            .world
            .resource_mut::<AudioState>()
            .play(
                &clip,
                &PlayOptions {
                    start_seconds: settings.start,
                    looping: settings.looped.is_some(),
                    loop_region: settings
                        .looped
                        .as_ref()
                        .map(|seconds| selected.clip.frames_of(seconds)),
                    playback_rate: settings.rate,
                    time_stretch: settings.stretch,
                    ..PlayOptions::default()
                },
            )
            .map_err(|error| error.to_string())?;
        Ok(Started::Playing(Box::new(Self {
            request: selected.clip.request,
            app,
            voice,
            manual,
            rendered_at: Instant::now(),
        })))
    }

    /// Run the engine's frame, and whether the voice is still going.
    pub(super) fn pump(&mut self) -> bool {
        if self.manual {
            let state = self.app.world.resource::<AudioState>();
            let rate = f64::from(state.clock_handle().sample_rate());
            let buffer_size = self.app.world.resource::<AudioConfig>().buffer_size as usize;
            // Manual output discards PCM. Keep catch-up work to one buffer so
            // a slow renderer still returns to the preview's control queue.
            let frames =
                ((self.rendered_at.elapsed().as_secs_f64() * rate) as usize).min(buffer_size);
            self.rendered_at = Instant::now();
            if state.render(frames).is_err() {
                return false;
            }
            drop(state);
        }
        self.app.update();
        self.app
            .world
            .resource::<AudioState>()
            .voice_state(self.voice)
            != VoiceState::Inactive
    }

    pub(super) fn holds(&self) -> Held {
        let state = self.app.world.resource::<AudioState>();
        let mixer = self.app.world.resource::<AudioMixer>();
        let inspection = AudioInspection::capture(&state, &mixer, None, None);
        Held {
            voices: inspection.voices.len(),
            devices: usize::from(state.output_mode() == Some(AudioOutputMode::Realtime)),
            loaded_clips: inspection.bank_assets.len(),
            resident_bytes: inspection.sample_memory.resident_bytes(),
        }
    }

    pub(super) fn transport(&self) -> Transport {
        match self
            .app
            .world
            .resource::<AudioState>()
            .voice_state(self.voice)
        {
            VoiceState::Paused => Transport::Paused,
            VoiceState::Inactive => Transport::Stopped,
            _ => Transport::Playing,
        }
    }

    /// Seconds from the start of the clip.
    pub(super) fn position(&self) -> f64 {
        self.app
            .world
            .resource::<AudioState>()
            .voice_monitor(self.voice)
            .map_or(0.0, |monitor| monitor.position_seconds())
    }

    pub(super) fn pause(&mut self) -> Result<(), String> {
        self.state(|state, voice| state.pause(voice))
    }

    pub(super) fn resume(&mut self) -> Result<(), String> {
        self.state(|state, voice| state.resume(voice))
    }

    pub(super) fn seek(&mut self, seconds: f32) -> Result<(), String> {
        self.state(|state, voice| state.seek(voice, seconds))
    }

    pub(super) fn set_loop(&mut self, region: Option<Range<u64>>) -> Result<(), String> {
        self.state(|state, voice| state.set_loop_region(voice, region))
    }

    fn set_rate(&mut self, rate: f32) -> Result<(), String> {
        self.state(|state, voice| state.set_playback_rate(voice, rate))
    }

    fn set_stretch(&mut self, options: TimeStretchOptions) -> Result<(), String> {
        self.state(|state, voice| state.set_time_stretch(voice, options))
    }

    fn state(
        &mut self,
        change: impl FnOnce(&mut AudioState, VoiceId) -> Result<(), acacia_audio::AudioError>,
    ) -> Result<(), String> {
        let voice = self.voice;
        let state = self.app.world.resource_mut::<AudioState>();
        change(state, voice).map_err(|error| error.to_string())
    }

    /// Render by hand and run the frame the render asks for, for a test that
    /// reads what comes out.
    #[cfg(test)]
    pub(super) fn render(&mut self, frames: usize) -> Vec<f32> {
        crate::workloads::wait::wait_until(
            "stream did not supply the next render block",
            None,
            || {
                let buffers = self
                    .app
                    .world
                    .resource::<AudioState>()
                    .stream_buffer_status();
                if buffers.active_decoders == 0 || buffers.buffered_frames >= frames as u64 {
                    return Some(());
                }

                None
            },
        );
        let output = self
            .app
            .world
            .resource::<AudioState>()
            .render(frames)
            .unwrap();
        self.app.update();
        output
    }
}

pub(crate) fn codec_of(file: &Path) -> Result<AudioCodec, String> {
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "wav" => Ok(AudioCodec::Wav),
        "ogg" => Ok(AudioCodec::Vorbis),
        "opus" => Ok(AudioCodec::Opus),
        "flac" => Ok(AudioCodec::Flac),
        "qoa" => Ok(AudioCodec::Qoa),
        "mp3" => Ok(AudioCodec::Mp3),
        _ => Err(format!(
            "'.{extension}' is not a sound file this editor plays."
        )),
    }
}

#[cfg(test)]
#[path = "../tests/preview/audition.rs"]
mod tests;
