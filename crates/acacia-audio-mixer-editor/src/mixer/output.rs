//! The output settings: what the author asks for, what a trial of that request
//! opens, and the edits that write it. All plain data, so a scripted host can
//! answer for the device and no test needs one.

use acacia_app::AuthoringSettingsProvider;
use acacia_audio::{
    Audio, AudioBackend, AudioDeviceInfo, AudioDeviceKind, AudioMixerSettings, AudioOutputFormat, AudioOutputMode,
    AudioPlugin, engine::AudioState, switch_audio_output_mode,
};
use acacia_loader::AssetLoaderPlugin;

use acacia_audio_session_editor::document::FieldEdit;

use super::error::{MixerPlanError, OutputHostError};
use acacia_audio_session_editor::catalog::load_mixer;

/// Where the output page's devices and trial streams come from.
pub trait OutputHost: Send + Sync + 'static {
    /// The devices that can play sound.
    fn devices(&self) -> Result<Vec<AudioDeviceInfo>, OutputHostError>;

    /// Open the output `config` asks for, say what opened, and close it again.
    fn open(&self, config: &AudioMixerSettings) -> Result<AudioOutputFormat, OutputHostError>;
}

/// The host a project runs on.
pub struct SystemOutputHost;

impl OutputHost for SystemOutputHost {
    fn devices(&self) -> Result<Vec<AudioDeviceInfo>, OutputHostError> {
        let devices = acacia_audio::engine::enumerate_devices()?;
        Ok(devices
            .into_iter()
            .filter(|device| device.kind == AudioDeviceKind::Output)
            .collect())
    }

    fn open(&self, config: &AudioMixerSettings) -> Result<AudioOutputFormat, OutputHostError> {
        let mut app = acacia_app::App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(config.clone());
        app.add_plugin(AudioPlugin::without_output());
        switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime)?;
        let format = AudioState::of(&app.world.resource::<Audio>())
            .output_format()
            .cloned()
            .ok_or(OutputHostError::NoFormatReported);
        let _ = app.shutdown();
        format
    }
}

/// The output settings the page edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputChoice {
    /// `None` is the host's default device.
    pub device: Option<String>,
    /// `None` is the device's backend, or else the platform's default.
    pub backend: Option<AudioBackend>,
    pub fallback: Option<AudioBackend>,
    pub sample_rate: u32,
    pub buffer_size: u32,
}

impl OutputChoice {
    pub fn of(config: &AudioMixerSettings) -> Self {
        Self {
            device: config.output_device.clone(),
            backend: config.output_backend,
            fallback: config.output_fallback_backend,
            sample_rate: config.sample_rate,
            buffer_size: config.buffer_size,
        }
    }

    /// `config` with this choice in it, or why the settings would refuse it.
    pub fn applied_to(&self, config: &AudioMixerSettings) -> Result<AudioMixerSettings, OutputHostError> {
        if let (Some(device), Some(backend)) = (&self.device, self.backend)
            && acacia_audio_mixer::engine::backend_from_device_id(device) != Some(backend)
        {
            return Err(OutputHostError::BackendMismatch {
                device: device.clone(),
                backend: acacia_audio_mixer::engine::backend_id(backend),
            });
        }
        let applied = {
            let mut settings = config
                .clone()
                .with_sample_rate(self.sample_rate)
                .with_buffer_size(self.buffer_size);
            settings.output_device = self.device.clone();
            settings.output_backend = self.backend;
            settings.output_fallback_backend = self.fallback;
            settings
        };
        applied.to_value_table()?;
        Ok(applied)
    }
}

/// What the author has typed over the document's output settings. A field they
/// have not touched follows the document.
#[derive(Debug, Clone, Default)]
pub struct OutputEntry {
    pub device: Option<String>,
    pub backend: Option<String>,
    pub fallback: Option<String>,
    pub sample_rate: Option<String>,
    pub buffer_size: Option<String>,
}

impl OutputEntry {
    /// The choice this entry makes over `config`, or what is wrong with it.
    pub fn choice(&self, config: &AudioMixerSettings) -> Result<OutputChoice, OutputHostError> {
        let mut choice = OutputChoice::of(config);
        if let Some(device) = &self.device {
            let device = device.trim();
            choice.device = (!device.is_empty()).then(|| device.to_string());
        }
        if let Some(backend) = &self.backend {
            choice.backend = parse_backend(backend)?;
        }
        if let Some(fallback) = &self.fallback {
            choice.fallback = parse_backend(fallback)?;
        }
        if let Some(rate) = &self.sample_rate {
            choice.sample_rate = parse_frames("sample rate", rate)?;
        }
        if let Some(buffer) = &self.buffer_size {
            choice.buffer_size = parse_frames("buffer size", buffer)?;
        }
        Ok(choice)
    }
}

fn parse_backend(text: &str) -> Result<Option<AudioBackend>, OutputHostError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    AudioBackend::ALL
        .iter()
        .copied()
        .find(|backend| acacia_audio_mixer::engine::backend_id(*backend) == text)
        .map(Some)
        .ok_or_else(|| OutputHostError::UnknownBackend { value: text.to_owned() })
}

fn parse_frames(what: &'static str, text: &str) -> Result<u32, OutputHostError> {
    let text = text.trim();
    text.parse().map_err(|source| OutputHostError::InvalidFrames {
        what,
        value: text.to_owned(),
        source,
    })
}

/// What trying a choice found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trial {
    /// The output asked for opened.
    Opened(AudioOutputFormat),
    /// An output opened, but not the one asked for: the fallback policy moved it.
    Moved(AudioOutputFormat),
    /// Nothing opened.
    Failed(String),
}

impl Trial {
    /// Why the settings must not take the choice this trial tried, if so.
    pub fn refusal(&self) -> Option<String> {
        match self {
            Trial::Opened(_) => None,
            Trial::Moved(format) => Some(format!(
                "That output did not open: {} opened in its place.",
                device_label(format)
            )),
            Trial::Failed(reason) => Some(format!("That output did not open: {reason}")),
        }
    }

    pub fn format(&self) -> Option<&AudioOutputFormat> {
        match self {
            Trial::Opened(format) | Trial::Moved(format) => Some(format),
            Trial::Failed(_) => None,
        }
    }
}

/// Open what `choice` asks for over `config`. The settings stay as they are.
pub fn try_output(host: &dyn OutputHost, config: &AudioMixerSettings, choice: &OutputChoice) -> Trial {
    let applied = match choice.applied_to(config) {
        Ok(applied) => applied,
        Err(reason) => return Trial::Failed(reason.to_string()),
    };
    let format = match host.open(&applied) {
        Ok(format) => format,
        Err(reason) => return Trial::Failed(reason.to_string()),
    };
    let wrong_device = choice
        .device
        .as_deref()
        .is_some_and(|device| device != format.device_id);
    let wrong_backend = choice.backend.is_some_and(|backend| backend != format.backend);
    if wrong_device || wrong_backend {
        Trial::Moved(format)
    } else {
        Trial::Opened(format)
    }
}

/// The edits that write `choice`, one per field that differs from `text`.
pub fn plan_output_settings(text: &str, choice: &OutputChoice) -> Result<Vec<FieldEdit>, MixerPlanError> {
    let current = load_mixer(text)?;
    choice.applied_to(&current)?;
    let was = OutputChoice::of(&current);
    let mut edits = Vec::new();
    if choice.device != was.device {
        edits.push(FieldEdit::set(
            "output_device",
            choice.device.as_deref().unwrap_or_default(),
        ));
    }
    if choice.backend != was.backend {
        edits.push(FieldEdit::set("output_backend", backend_text(choice.backend)));
    }
    if choice.fallback != was.fallback {
        edits.push(FieldEdit::set("output_fallback_backend", backend_text(choice.fallback)));
    }
    if choice.sample_rate != was.sample_rate {
        edits.push(FieldEdit::set("sample_rate", choice.sample_rate.to_string()));
    }
    if choice.buffer_size != was.buffer_size {
        edits.push(FieldEdit::set("buffer_size", choice.buffer_size.to_string()));
    }
    Ok(edits)
}

/// A blank edit takes the key out of the file.
fn backend_text(backend: Option<AudioBackend>) -> &'static str {
    backend.map_or("", acacia_audio_mixer::engine::backend_id)
}

fn backend_label(backend: Option<AudioBackend>, absent: &str) -> String {
    backend.map_or_else(
        || absent.to_string(),
        |backend| acacia_audio_mixer::engine::backend_id(backend).to_string(),
    )
}

fn device_label(format: &AudioOutputFormat) -> String {
    if format.device_name.is_empty() {
        format!(
            "the {} default device",
            acacia_audio_mixer::engine::backend_id(format.backend)
        )
    } else {
        format!(
            "{} ({})",
            format.device_name,
            acacia_audio_mixer::engine::backend_id(format.backend)
        )
    }
}

/// What the settings ask for.
pub fn requested_text(choice: &OutputChoice) -> String {
    format!(
        "Requested: {} on {}, {} Hz, {} frames",
        choice.device.as_deref().unwrap_or("the default device"),
        backend_label(choice.backend, "the default backend"),
        choice.sample_rate,
        choice.buffer_size,
    )
}

/// What the last trial opened, next to what it was asked for.
pub fn actual_text(trial: Option<&Trial>) -> String {
    let Some(trial) = trial else {
        return "Actual: not tried yet".to_string();
    };
    let Some(format) = trial.format() else {
        return "Actual: nothing opened".to_string();
    };
    format!(
        "Actual: {}, {} Hz, {}",
        device_label(format),
        format.sample_rate,
        layout_text(format.channels),
    )
}

fn layout_text(channels: u16) -> String {
    match channels {
        1 => "mono".to_string(),
        2 => "stereo".to_string(),
        channels => format!("{channels} discrete channels"),
    }
}

/// What the device buffers, and how far behind that puts the sound.
pub fn buffering_text(trial: Option<&Trial>) -> String {
    let Some(format) = trial.and_then(Trial::format) else {
        return "Buffering: unknown until an output opens".to_string();
    };
    let buffering = format.buffering;
    let frames = buffering
        .callback_frames
        .or(buffering.requested_frames)
        .map_or_else(|| "host-chosen".to_string(), |frames| frames.to_string());
    let mut text = format!("Buffering: {frames} frames a callback");
    if let Some(requested) = buffering.requested_frames {
        text.push_str(&format!(", {requested} requested"));
    }
    text.push_str(&format!("\n{}", latency_text(format)));
    text
}

fn latency_text(format: &AudioOutputFormat) -> String {
    let buffering = format.buffering;
    let Some(frames) = buffering.callback_frames.or(buffering.requested_frames) else {
        return "Latency: unknown".to_string();
    };
    let callback = f64::from(frames) * 1000.0 / f64::from(format.sample_rate.max(1));
    match buffering.device_latency_nanos {
        Some(nanos) => format!(
            "Latency: about {:.1} ms, {callback:.1} ms a callback and {:.1} ms in the device",
            callback + nanos as f64 / 1e6,
            nanos as f64 / 1e6,
        ),
        None => format!("Latency: at least {callback:.1} ms a callback; the device reports none"),
    }
}

/// The order an open goes through when the output asked for cannot open.
pub fn fallback_text(choice: &OutputChoice) -> String {
    let mut steps = vec![
        choice
            .device
            .clone()
            .unwrap_or_else(|| "the default device".to_string()),
    ];
    let backend = choice.backend.or_else(|| {
        choice
            .device
            .as_deref()
            .and_then(acacia_audio_mixer::engine::backend_from_device_id)
    });
    if choice.device.is_some() {
        steps.push(format!(
            "the default device of {}",
            backend_label(backend, "the default backend")
        ));
    }
    if let Some(fallback) = choice.fallback.filter(|fallback| Some(*fallback) != backend) {
        steps.push(format!(
            "the default device of {}",
            acacia_audio_mixer::engine::backend_id(fallback)
        ));
    }
    format!("Fallback: {}, then an error", steps.join(", then "))
}

/// The device list, with the default marked and an unavailable selection named.
pub fn devices_text(devices: &[AudioDeviceInfo], choice: &OutputChoice) -> String {
    let mut lines: Vec<String> = devices
        .iter()
        .map(|device| {
            let channels = device
                .channels
                .map_or_else(String::new, |channels| format!(", {channels} channels"));
            let rate = device
                .sample_rate
                .map_or_else(String::new, |rate| format!(", {rate} Hz"));
            let default = if device.is_default { " (default)" } else { "" };
            format!("{}{default} [{}]{channels}{rate}", device.name, device.id)
        })
        .collect();
    if lines.is_empty() {
        lines.push("No output devices".to_string());
    }
    if let Some(device) = &choice.device
        && !devices.iter().any(|listed| &listed.id == device)
    {
        lines.push(format!("Unavailable: {device} is not connected"));
    }
    lines.join("\n")
}

/// Which settings take effect when, so nobody waits for one that needs a restart.
pub const RESTART_TEXT: &str = "Restart the output for: sample rate, buffer size, command queue \
    capacity.\nApplied live: device, backend, fallback, mode.";
