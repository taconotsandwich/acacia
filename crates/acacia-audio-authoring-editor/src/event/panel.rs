//! The event document's general panel and its checks.

use acacia_audio::engine::AssetReferences;
use acacia_audio::engine::Validate;
use acacia_audio::{AudioEventDefinition, Instrument};
use acacia_ui_api::UIEvent;

use acacia_audio_session_editor::document::{
    AudioPanel, Diagnostic, PanelError, PanelHost, action_text, asset_reference_diagnostics, bus_reference_diagnostics,
    parse_valid,
};
use acacia_audio_session_editor::{audio_panel, document_check};

use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;

const NAME: &str = "event-name";
const BUS: &str = "event-bus";
const CLIP: &str = "event-clip";
const PRIORITY: &str = "event-priority";

acacia_editor_rs::package_asset!("event/event.html");

audio_panel! {
    id: "acacia-audio.event.general",
    title: "General",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/event/event.html",
    landmark: NAME,
    order: 0,
    actions: &[NAME, BUS, CLIP, PRIORITY],
    make: || Box::new(EventPanel),
}

document_check!(EVENT_DATA_TYPE, check_event);

/// The text of a new event named `name`: a sound the game supplies at play,
/// so it starts out referring to nothing.
pub fn event_template(name: &str) -> String {
    format!(
        "type = \"{EVENT_DATA_TYPE}\"\nname = \"{name}\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"oldest\"\n\n[instrument]\ntype = \"programmer\"\nname = \"{name}\"\n"
    )
}

/// What the importer would refuse, then what it cannot resolve in this
/// project, then the buses the mixer does not declare.
fn check_event(text: &str) -> Vec<Diagnostic> {
    let event = match parse_valid(text, AudioEventDefinition::validate) {
        Ok(event) => event,
        Err(diagnostic) => return vec![diagnostic],
    };
    let mut diagnostics = asset_reference_diagnostics(event.asset_references());
    diagnostics.extend(bus_reference_diagnostics("bus", [event.bus.as_str()]));
    diagnostics
}

struct EventPanel;

impl AudioPanel for EventPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let event: AudioEventDefinition = host.document.read()?;
        host.set_text(NAME, &event.name)?;
        host.set_text(BUS, &event.bus)?;
        host.set_text(PRIORITY, &event.priority.value().to_string())?;
        let clip = match &event.instrument {
            Instrument::Single { clip } => clip.as_str(),
            _ => "",
        };
        host.set_text(CLIP, clip)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: &UIEvent) -> Result<(), PanelError> {
        let Some(text) = action_text(action)? else {
            return Ok(());
        };
        match action.authored_id() {
            NAME => Ok(host
                .document
                .stage(|event: &mut AudioEventDefinition| event.name = text)?),
            BUS => Ok(host
                .document
                .stage(|event: &mut AudioEventDefinition| event.bus = text)?),
            CLIP => set_clip(host, text),
            PRIORITY => match text.parse::<u8>() {
                Ok(priority) => Ok(host.document.stage(|event: &mut AudioEventDefinition| {
                    event.priority = acacia_audio::AudioPriority::new(priority)
                })?),
                Err(_) => {
                    host.document.report(Diagnostic::error(
                        Some("priority"),
                        format!("'{text}' is not a priority from 0 to 255."),
                    ));
                    Ok(())
                }
            },
            _ => Ok(()),
        }
    }
}

/// The clip field plays one clip. It takes over only a programmer sound or
/// another single clip: a richer instrument edits in its own panel.
fn set_clip(host: &mut PanelHost<'_>, clip: String) -> Result<(), PanelError> {
    let event: AudioEventDefinition = host.document.read()?;
    match event.instrument {
        Instrument::Single { .. } | Instrument::Programmer { .. } => Ok(host
            .document
            .stage(|event: &mut AudioEventDefinition| event.instrument = Instrument::Single { clip })?),
        _ => {
            host.document.report(Diagnostic::error(
                Some("instrument"),
                "This event's instrument does not play one clip.",
            ));
            Ok(())
        }
    }
}
