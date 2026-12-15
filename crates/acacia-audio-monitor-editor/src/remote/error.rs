//! Typed errors for the Remote Audio window and session.

use std::fmt;
use std::num::ParseIntError;
use std::sync::Arc;

use acacia_inspection::RemoteWireError;

use crate::live::views::LiveSourceError;
use acacia_audio_mixer_editor::mixer::MixerPlanError;
use acacia_audio_session_editor::catalog::CatalogError;
use acacia_audio_session_editor::document::DocumentError;
use acacia_audio_session_editor::live::LiveError;

/// Failure when connecting to a remote game, parsing remote controls or rows,
/// resolving authored targets, or sending edits.
#[derive(Debug)]
pub enum RemoteMixError {
    Catalog(CatalogError),
    Live(LiveError),
    LiveSource(LiveSourceError),
    Document(DocumentError),
    ParseEvent(toml::de::Error),
    SerializeEdit(serde_json::Error),
    InvalidEndpoint {
        address: String,
        source: RemoteWireError,
    },
    MissingToken,
    InvalidToken(RemoteWireError),
    NotConnected,
    NotInspected,
    InvalidRowNumber {
        value: String,
        source: ParseIntError,
    },
    RowOutOfRange {
        row: usize,
    },
    InvalidControlValue {
        value: String,
    },
    InvalidWindowSpec,
    UnsupportedDataControl,
    MissingBus {
        bus: String,
    },
    MissingVca {
        vca: String,
    },
    MissingSecondaryOutput {
        name: String,
    },
    MissingEventParameter {
        parameter: String,
    },
    MissingGlobalParameter {
        name: String,
    },
    NonContinuousParameter {
        name: String,
    },
    ChainMismatch {
        bus: String,
    },
    UnstoredParameter {
        name: String,
    },
    MissingEventAsset {
        name: String,
    },
    AmbiguousEventAsset {
        name: String,
    },
    MissingEventAssetId {
        path: String,
    },
    AssetNotRead {
        id: String,
    },
    ReadAsset {
        id: String,
        source: Arc<dyn std::error::Error + Send + Sync>,
    },
    MixerPlan(MixerPlanError),
}

impl From<MixerPlanError> for RemoteMixError {
    fn from(error: MixerPlanError) -> Self {
        Self::MixerPlan(error)
    }
}

impl From<CatalogError> for RemoteMixError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

impl From<LiveError> for RemoteMixError {
    fn from(error: LiveError) -> Self {
        Self::Live(error)
    }
}

impl From<LiveSourceError> for RemoteMixError {
    fn from(error: LiveSourceError) -> Self {
        Self::LiveSource(error)
    }
}

impl From<DocumentError> for RemoteMixError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<toml::de::Error> for RemoteMixError {
    fn from(error: toml::de::Error) -> Self {
        Self::ParseEvent(error)
    }
}

impl From<serde_json::Error> for RemoteMixError {
    fn from(error: serde_json::Error) -> Self {
        Self::SerializeEdit(error)
    }
}

impl fmt::Display for RemoteMixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Catalog(error) => write!(f, "{error}"),
            Self::Live(error) => write!(f, "{error}"),
            Self::LiveSource(error) => write!(f, "{error}"),
            Self::Document(error) => write!(f, "{error}"),
            Self::ParseEvent(error) => write!(f, "{error}"),
            Self::SerializeEdit(error) => write!(f, "{error}"),
            Self::InvalidEndpoint { address, .. } => {
                write!(f, "'{address}' is not an inspection endpoint or address:port.")
            }
            Self::MissingToken => write!(f, "The game's inspect token is needed to connect."),
            Self::InvalidToken(error) => {
                write!(f, "Invalid inspect token (expected 64 hex characters): {error}")
            }
            Self::NotConnected => write!(f, "Not connected."),
            Self::NotInspected => write!(f, "The game's audio has not been inspected yet."),
            Self::InvalidRowNumber { value, .. } => write!(f, "'{value}' is not a row number."),
            Self::RowOutOfRange { row } => write!(f, "There is no row {row}."),
            Self::InvalidControlValue { value } => write!(f, "'{value}' is not a value this takes."),
            Self::InvalidWindowSpec => write!(
                f,
                "Give threshold_db ratio attack_seconds release_seconds release_mode, or off."
            ),
            Self::UnsupportedDataControl => write!(f, "This holds data no control here plays."),
            Self::MixerPlan(error) => write!(f, "{error}"),
            Self::ReadAsset { source, .. } => write!(f, "{source}"),
            Self::MissingBus { bus } => write!(f, "The mixer declares no bus '{bus}'."),
            Self::MissingVca { vca } => write!(f, "The mixer declares no VCA '{vca}'."),
            Self::MissingSecondaryOutput { name } => write!(f, "The mixer has no output '{name}'."),
            Self::MissingEventParameter { parameter } => {
                write!(f, "The event declares no parameter '{parameter}'.")
            }
            Self::MissingGlobalParameter { name } => {
                write!(f, "The mixer's bus table declares no parameter '{name}'.")
            }
            Self::NonContinuousParameter { name } => {
                write!(f, "Parameter '{name}' is not continuous.")
            }
            Self::ChainMismatch { bus } => {
                write!(f, "The chain of '{bus}' in the file is not the one the game played.")
            }
            Self::UnstoredParameter { name } => write!(f, "The file has no key for {name}."),
            Self::MissingEventAsset { name } => write!(
                f,
                "No event asset in the project is named '{name}', so this stays on the game."
            ),
            Self::AmbiguousEventAsset { name } => write!(
                f,
                "More than one event asset is named '{name}', so this stays on the game."
            ),
            Self::MissingEventAssetId { path } => write!(f, "Event asset {path} has no id."),
            Self::AssetNotRead { id } => write!(f, "Asset {id} has not been read."),
        }
    }
}

impl std::error::Error for RemoteMixError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Catalog(error) => Some(error),
            Self::Live(error) => Some(error),
            Self::LiveSource(error) => Some(error),
            Self::Document(error) => Some(error),
            Self::MixerPlan(error) => Some(error),
            Self::ParseEvent(error) => Some(error),
            Self::SerializeEdit(error) => Some(error),
            Self::InvalidEndpoint { source, .. } | Self::InvalidToken(source) => Some(source),
            Self::InvalidRowNumber { source, .. } => Some(source),
            Self::ReadAsset { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}
