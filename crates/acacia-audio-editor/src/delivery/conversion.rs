//! The conversion profile's panel: the settings its clips encode with, and the
//! build targets that encode differently. The importer does the encoding.

use acacia_audio::{
    AudioCodec, AudioConversionProfile, AudioConversionSettings, AudioConversionTarget,
};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use crate::document::{
    AudioPanel, Diagnostic, PanelHost, action_text, audio_panel, document_check,
};

pub const CONVERSION_DATA_TYPE: &str = "acacia.audio.audioconversionprofile";

/// The targets a build can name. An override for anything else never applies.
const BUILD_TARGETS: [&str; 7] = [
    "windows", "linux", "macos", "android", "ios", "ios-sim", "web",
];

const NAME: &str = "conversion-name";
const TARGET: &str = "conversion-target";
const CODEC: &str = "conversion-codec";
const CHANNELS: &str = "conversion-channels";
const SAMPLE_RATE: &str = "conversion-sample-rate";
const QUALITY: &str = "conversion-quality";
const REMOVE: &str = "conversion-remove-target";
const TARGETS: &str = "conversion-targets";

acacia_editor_rs::package_asset!("delivery/conversion.html");

audio_panel! {
    id: "acacia-audio.delivery.conversion",
    title: "Conversion",
    data_type: CONVERSION_DATA_TYPE,
    document: "package://acacia-audio/delivery/conversion.html",
    landmark: NAME,
    order: 0,
    actions: &[NAME, TARGET, CODEC, CHANNELS, SAMPLE_RATE, QUALITY, REMOVE],
    make: || Box::new(ConversionPanel::default()),
}

document_check!(CONVERSION_DATA_TYPE, check_targets);

/// The text of a new profile named `name`, which encodes every target alike.
pub fn conversion_template(name: &str) -> String {
    format!(
        "type = \"{CONVERSION_DATA_TYPE}\"\nname = \"{name}\"\n\n[settings]\ncodec = \"Opus\"\n"
    )
}

fn check_targets(text: &str) -> Vec<Diagnostic> {
    let Ok(profile) = toml::from_str::<AudioConversionProfile>(text) else {
        return Vec::new();
    };
    profile
        .targets
        .iter()
        .filter(|target| !BUILD_TARGETS.contains(&target.target.as_str()))
        .map(|target| Diagnostic::error(Some("targets"), unknown_target(&target.target)))
        .collect()
}

fn unknown_target(target: &str) -> String {
    format!(
        "'{target}' is not a build target: use {}.",
        BUILD_TARGETS.join(", ")
    )
}

fn parse_codec(text: &str) -> Result<AudioCodec, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "wav" => Ok(AudioCodec::Wav),
        "vorbis" => Ok(AudioCodec::Vorbis),
        "opus" => Ok(AudioCodec::Opus),
        "flac" => Ok(AudioCodec::Flac),
        "qoa" => Ok(AudioCodec::Qoa),
        "mp3" => Ok(AudioCodec::Mp3),
        _ => Err(format!("'{text}' is not a codec.")),
    }
}

/// Nothing keeps the source's value.
fn parse_optional<T: std::str::FromStr>(text: &str, what: &str) -> Result<Option<T>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse()
        .map(Some)
        .map_err(|_| format!("'{text}' is not {what}."))
}

fn optional_text<T: ToString>(value: Option<T>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

/// One line per build target: what it encodes with, and whether it overrides.
pub fn target_lines(profile: &AudioConversionProfile) -> String {
    BUILD_TARGETS
        .iter()
        .map(|target| {
            let settings = profile.settings_for(target);
            let channels = settings
                .channels
                .map_or("source channels".to_owned(), |channels| {
                    format!("{channels} channels")
                });
            let rate = settings
                .sample_rate
                .map_or("source rate".to_owned(), |rate| format!("{rate} Hz"));
            let overridden = if profile.targets.iter().any(|entry| entry.target == *target) {
                " (override)"
            } else {
                ""
            };
            format!(
                "{target}: {:?}, {channels}, {rate}, quality {}{overridden}",
                settings.codec, settings.quality
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `profile` with `edit` applied to the settings of `target`, or to its own
/// without one. A target encoding as the profile does starts from its settings.
fn with_settings(
    profile: &AudioConversionProfile,
    target: Option<&str>,
    edit: impl FnOnce(&mut AudioConversionSettings),
) -> AudioConversionProfile {
    let mut profile = profile.clone();
    let settings = match target {
        None => &mut profile.settings,
        Some(target) => {
            let index = profile
                .targets
                .iter()
                .position(|entry| entry.target == target)
                .unwrap_or_else(|| {
                    profile.targets.push(AudioConversionTarget {
                        target: target.to_owned(),
                        settings: profile.settings,
                    });
                    profile.targets.len() - 1
                });
            &mut profile.targets[index].settings
        }
    };
    edit(settings);
    profile
}

/// The field `id` of the settings of `target`, set from `text`. A combination
/// the importer cannot encode is refused here, before it reaches the document.
fn edited(
    profile: &AudioConversionProfile,
    target: Option<&str>,
    id: &str,
    text: &str,
) -> Result<AudioConversionProfile, String> {
    let edit: Box<dyn FnOnce(&mut AudioConversionSettings)> = match id {
        CODEC => {
            let codec = parse_codec(text)?;
            Box::new(move |settings| settings.codec = codec)
        }
        CHANNELS => {
            let channels = parse_optional(text, "a channel count")?;
            Box::new(move |settings| settings.channels = channels)
        }
        SAMPLE_RATE => {
            let rate = parse_optional(text, "a sample rate in Hz")?;
            Box::new(move |settings| settings.sample_rate = rate)
        }
        QUALITY => {
            let quality = text
                .trim()
                .parse()
                .map_err(|_| format!("'{text}' is not a quality from 0 to 1."))?;
            Box::new(move |settings| settings.quality = quality)
        }
        _ => return Err(format!("'{id}' is not a conversion setting.")),
    };
    let profile = with_settings(profile, target, edit);
    profile.validate().map_err(|error| error.to_string())?;
    Ok(profile)
}

/// The target `text` names, or the profile's own settings with none.
fn parse_target(text: &str) -> Result<Option<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if BUILD_TARGETS.contains(&text) {
        Ok(Some(text.to_owned()))
    } else {
        Err(unknown_target(text))
    }
}

/// Which settings the fields show is the panel's: it is a view, not the document's.
#[derive(Default)]
struct ConversionPanel {
    target: Option<String>,
}

impl ConversionPanel {
    fn remove_target(&self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let profile: AudioConversionProfile = host.document.read()?;
        let overridden = self
            .target
            .as_deref()
            .filter(|target| profile.targets.iter().any(|entry| entry.target == *target));
        let Some(target) = overridden else {
            host.document.report(Diagnostic::error(
                Some(TARGET),
                "Name a target with an override to remove it.",
            ));
            return Ok(());
        };
        let target = target.to_owned();
        host.document.stage(|profile: &mut AudioConversionProfile| {
            profile.targets.retain(|entry| entry.target != target);
        })
    }
}

impl AudioPanel for ConversionPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let profile: AudioConversionProfile = host.document.read()?;
        let settings = self
            .target
            .as_deref()
            .map_or(&profile.settings, |target| profile.settings_for(target));
        host.set_text(NAME, &profile.name)?;
        host.set_text(TARGET, self.target.as_deref().unwrap_or_default())?;
        host.set_text(CODEC, &format!("{:?}", settings.codec))?;
        host.set_text(CHANNELS, &optional_text(settings.channels))?;
        host.set_text(SAMPLE_RATE, &optional_text(settings.sample_rate))?;
        host.set_text(QUALITY, &settings.quality.to_string())?;
        host.set_text(TARGETS, &target_lines(&profile))
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if id == REMOVE {
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            self.remove_target(host)?;
            return self.present(host);
        }
        let Some(text) = action_text(&action)? else {
            return Ok(());
        };
        let result = match id {
            NAME => host.document.stage(|profile: &mut AudioConversionProfile| {
                profile.name = text.clone();
            }),
            TARGET => parse_target(&text).map(|target| self.target = target),
            _ => {
                let profile: AudioConversionProfile = host.document.read()?;
                edited(&profile, self.target.as_deref(), id, &text).and_then(|profile| {
                    host.document
                        .stage(|document: &mut AudioConversionProfile| *document = profile)
                })
            }
        };
        match result {
            Ok(()) => self.present(host),
            Err(message) => {
                host.document.report(Diagnostic::error(Some(id), message));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/delivery/conversion.rs"]
mod tests;
