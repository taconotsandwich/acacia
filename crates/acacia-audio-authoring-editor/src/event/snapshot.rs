//! The snapshot document's panel and its checks.

use std::fmt;
use std::num::ParseFloatError;

use acacia_audio::SnapshotData;
use acacia_editor_rs::ui::presentation::UiActionEvent;

use acacia_audio_session_editor::document::{
    AudioPanel, Diagnostic, PanelError, PanelHost, action_text, bus_reference_diagnostics, parse_valid,
};
use acacia_audio_session_editor::{audio_panel, document_check};

use acacia_audio_session_editor::catalog::SNAPSHOT_DATA_TYPE;

const NAME: &str = "snapshot-name";
const PRIORITY: &str = "snapshot-priority";
const FADE_IN: &str = "snapshot-fade-in";
const FADE_OUT: &str = "snapshot-fade-out";
const BUS_VOLUMES: &str = "snapshot-bus-volumes";

acacia_editor_rs::package_asset!("event/snapshot.html");

audio_panel! {
    id: "acacia-audio.event.snapshot",
    title: "Snapshot",
    data_type: SNAPSHOT_DATA_TYPE,
    document: "package://acacia-audio/event/snapshot.html",
    landmark: NAME,
    order: 0,
    actions: &[NAME, PRIORITY, FADE_IN, FADE_OUT, BUS_VOLUMES],
    make: || Box::new(SnapshotPanel),
}

document_check!(SNAPSHOT_DATA_TYPE, check_snapshot);

/// The text of a new snapshot named `name`, which overrides nothing yet.
pub fn snapshot_template(name: &str) -> String {
    format!(
        "type = \"{SNAPSHOT_DATA_TYPE}\"\nname = \"{name}\"\npriority = 128\nfade_in_seconds = 0.0\nfade_out_seconds = 0.0\n"
    )
}

fn check_snapshot(text: &str) -> Vec<Diagnostic> {
    let snapshot = match parse_valid(text, SnapshotData::validate) {
        Ok(snapshot) => snapshot,
        Err(diagnostic) => return vec![diagnostic],
    };
    bus_reference_diagnostics("bus_volumes", snapshot.bus_volumes.iter().map(|(bus, _)| bus.as_str()))
}

/// `Music=-6, SFX=0`, the form the bus volumes field shows and takes.
pub fn format_bus_volumes(volumes: &[(String, f32)]) -> String {
    volumes
        .iter()
        .map(|(bus, volume)| format!("{bus}={volume}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Failure when parsing a `bus=volume` list for a snapshot document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusVolumeParseError {
    MissingSeparator { entry: String },
    InvalidVolume { entry: String, source: ParseFloatError },
}

impl fmt::Display for BusVolumeParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingSeparator { entry } => write!(f, "'{entry}' is not bus=volume."),
            Self::InvalidVolume { entry, .. } => write!(f, "'{entry}' does not give a volume in dB."),
        }
    }
}

impl std::error::Error for BusVolumeParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidVolume { source, .. } => Some(source),
            Self::MissingSeparator { .. } => None,
        }
    }
}

pub fn parse_bus_volumes(text: &str) -> Result<Vec<(String, f32)>, BusVolumeParseError> {
    text.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (bus, volume) = entry
                .split_once('=')
                .ok_or_else(|| BusVolumeParseError::MissingSeparator {
                    entry: entry.to_owned(),
                })?;
            let volume = volume
                .trim()
                .parse::<f32>()
                .map_err(|source| BusVolumeParseError::InvalidVolume {
                    entry: entry.to_owned(),
                    source,
                })?;
            Ok((bus.trim().to_string(), volume))
        })
        .collect()
}

struct SnapshotPanel;

impl AudioPanel for SnapshotPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let snapshot: SnapshotData = host.document.read()?;
        host.set_text(NAME, &snapshot.name)?;
        host.set_text(PRIORITY, &snapshot.priority.to_string())?;
        host.set_text(FADE_IN, &snapshot.fade_in_seconds.to_string())?;
        host.set_text(FADE_OUT, &snapshot.fade_out_seconds.to_string())?;
        host.set_text(BUS_VOLUMES, &format_bus_volumes(&snapshot.bus_volumes))
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let Some(text) = action_text(&action)? else {
            return Ok(());
        };
        let id = action
            .authored_id()
            .map_err(|error| PanelError::Ui(error.to_string()))?;
        let edit = parse_edit(id, &text);
        match edit {
            Ok(Some(edit)) => Ok(host.document.stage(edit)?),
            Ok(None) => Ok(()),
            Err(message) => {
                host.document.report(Diagnostic::error(Some(id), message));
                Ok(())
            }
        }
    }
}

type SnapshotEdit = Box<dyn FnOnce(&mut SnapshotData)>;

fn parse_edit(id: &str, text: &str) -> Result<Option<SnapshotEdit>, String> {
    let seconds = || {
        text.parse::<f32>()
            .map_err(|_| format!("'{text}' is not a time in seconds."))
    };
    Ok(Some(match id {
        NAME => {
            let name = text.to_string();
            Box::new(move |snapshot| snapshot.name = name)
        }
        PRIORITY => {
            let priority = text
                .parse::<u8>()
                .map_err(|_| format!("'{text}' is not a priority from 0 to 255."))?;
            Box::new(move |snapshot| snapshot.priority = priority)
        }
        FADE_IN => {
            let fade = seconds()?;
            Box::new(move |snapshot| snapshot.fade_in_seconds = fade)
        }
        FADE_OUT => {
            let fade = seconds()?;
            Box::new(move |snapshot| snapshot.fade_out_seconds = fade)
        }
        BUS_VOLUMES => {
            let volumes = parse_bus_volumes(text).map_err(|error| error.to_string())?;
            Box::new(move |snapshot| snapshot.bus_volumes = volumes)
        }
        _ => return Ok(None),
    }))
}
