use std::cell::Cell;
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_app::App;
use acacia_audio::engine::AudioState;
use acacia_audio::{
    AudioBackend, AudioBank, AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioCodec, AudioError,
    AudioMixerSettings, AudioOutputMode, AudioPlugin, switch_audio_output_mode,
};
use acacia_audio_codec::stream::source::StreamSource;
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, EditorContextError, EditorEventKind, json};
use acacia_loader::AssetLoaderPlugin;

/// Failure when following play state or loading a preview clip for editor audition.
#[derive(Debug)]
pub enum PreviewOutputError {
    EditorContext(EditorContextError),
    UnsupportedExtension(String),
    Audio(AudioError),
    EmptyClip,
}

impl From<EditorContextError> for PreviewOutputError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<AudioError> for PreviewOutputError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl fmt::Display for PreviewOutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => write!(f, "{error}"),
            Self::UnsupportedExtension(extension) => {
                write!(f, "'.{extension}' is not a sound file this editor plays.")
            }
            Self::Audio(error) => write!(f, "{error}"),
            Self::EmptyClip => write!(f, "The clip loaded but holds no sound."),
        }
    }
}

impl std::error::Error for PreviewOutputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::Audio(error) => Some(error),
            _ => None,
        }
    }
}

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
    pub fn engine(self, config: AudioMixerSettings) -> App {
        let output_backend = (self == Self::Unavailable).then_some(if cfg!(target_os = "windows") {
            AudioBackend::CoreAudio
        } else {
            AudioBackend::Wasapi
        });
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(AudioMixerSettings {
            output_backend,
            ..config
        });
        app.add_plugin(AudioPlugin::without_output());
        app
    }

    /// Take the device, where this output has one.
    pub fn open(self, app: &mut App) -> Result<(), acacia_audio::AudioError> {
        if self != Self::Manual {
            switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime)?;
        }
        Ok(())
    }
}

thread_local! {
    static OUTPUT: Cell<PreviewOutput> = Cell::default();
}

/// Choose what this session's previews render to, from the next one on. Call
/// on the session thread.
pub fn set_preview_output(output: PreviewOutput) {
    OUTPUT.set(output);
}

/// What previews render to. Anything else on the session thread that needs an
/// output takes the same one. Call on the session thread.
pub fn preview_output() -> PreviewOutput {
    OUTPUT.get()
}

/// Keep `playing` true while the game has the output, until the returned
/// subscription is given up.
pub fn follow_play(playing: &Arc<AtomicBool>) -> Result<u64, PreviewOutputError> {
    let context = EditorContext::current()?;
    let state = context.invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({}))?;
    playing.store(state.as_str() != Some("Edit"), Ordering::Release);
    let playing = playing.clone();
    Ok(context.subscribe(EditorEventKind::PlayModeChanged, move |event| {
        playing.store(
            event.data.get("state").and_then(|state| state.as_str()) != Some("Edit"),
            Ordering::Release,
        );
    })?)
}

pub fn codec_of(file: &Path) -> Result<AudioCodec, PreviewOutputError> {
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
        _ => Err(PreviewOutputError::UnsupportedExtension(extension)),
    }
}

/// Loads a single clip into an existing `bank` on `state` from `file`.
pub fn load_clip_into_bank(
    state: &AudioState,
    bank: AudioBank,
    asset: &str,
    file: &Path,
    load_type: AudioClipLoadType,
    max_frames: u64,
) -> Result<Arc<AudioClip>, PreviewOutputError> {
    let codec = codec_of(file)?;
    let banks = state.banks();
    banks.load_clip(
        bank,
        asset,
        StreamSource::Path(Arc::from(file)),
        AudioBankLoadOptions {
            codec,
            load_type,
            max_frames,
        },
    )?;
    banks
        .asset::<AudioClip>(bank, asset)?
        .get()
        .ok_or(PreviewOutputError::EmptyClip)
}

/// Creates a dedicated bank named `bank_name` and loads a single clip from `file`.
pub fn load_single_clip(
    state: &AudioState,
    bank_name: &str,
    asset: &str,
    file: &Path,
    load_type: AudioClipLoadType,
    max_frames: u64,
) -> Result<Arc<AudioClip>, PreviewOutputError> {
    let bank = state.banks().create(bank_name)?;
    load_clip_into_bank(state, bank, asset, file, load_type, max_frames)
}

#[cfg(test)]
#[path = "tests/output.rs"]
mod tests;
