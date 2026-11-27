use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_app::App;
use acacia_audio::{
    AudioBackend, AudioCodec, AudioConfig, AudioOutputMode, AudioPlugin, switch_audio_output_mode,
};
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, EditorEventKind, json};
use acacia_loader::AssetLoaderPlugin;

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
    pub fn engine(self, config: AudioConfig) -> App {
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
pub fn follow_play(playing: &Arc<AtomicBool>) -> Result<u64, String> {
    let context = EditorContext::current()?;
    let state = context.invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({}))?;
    playing.store(state.as_str() != Some("Edit"), Ordering::Release);
    let playing = playing.clone();
    context
        .events
        .subscribe(EditorEventKind::PlayModeChanged, move |event| {
            playing.store(
                event.data.get("state").and_then(|state| state.as_str()) != Some("Edit"),
                Ordering::Release,
            );
        })
}

pub fn codec_of(file: &Path) -> Result<AudioCodec, String> {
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
