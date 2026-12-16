use std::fmt;

use acacia_app::{SettingsDecodeError, SettingsError};
use acacia_bindgen::audio_bus_gen::AudioBusGenError;
use acacia_editor_rs::{EditorContextError, EditorGuiError, EditorWindowError, UIPresentationError};

/// Failure when reading, writing, staging, or presenting an editor audio document.
#[derive(Debug)]
pub enum DocumentError {
    EditorContext(EditorContextError),
    EditorGui(EditorGuiError),
    UIPresentation(UIPresentationError),
    EditorWindow(EditorWindowError),
    UnexpectedReply {
        route: &'static str,
        expected: &'static str,
        reply: String,
    },
    InvalidBase64 {
        route: &'static str,
        source: base64::DecodeError,
    },
    SerializeToml(toml::ser::Error),
    ParseToml(toml::de::Error),
    ParseTomlDocument(toml_edit::TomlError),
    InvalidUtf8(std::string::FromUtf8Error),
    IO {
        path: String,
        source: std::io::Error,
    },
    NoProjectOpen,
    MissingTypeHeader {
        path: String,
    },
    SettingsRequireFieldEdits,
    AssetsRequireTextSave,
    InvalidDocumentName {
        name: String,
    },
    AlreadyExists {
        path: String,
    },
    MissingGui(String),
    NoPanelForDataType {
        data_type: String,
    },
    AudioBusConfig(AudioBusGenError),
    SettingsTable(SettingsDecodeError),
    Settings(SettingsError),
}

impl From<EditorContextError> for DocumentError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<EditorGuiError> for DocumentError {
    fn from(error: EditorGuiError) -> Self {
        Self::EditorGui(error)
    }
}

impl From<UIPresentationError> for DocumentError {
    fn from(error: UIPresentationError) -> Self {
        Self::UIPresentation(error)
    }
}

impl From<EditorWindowError> for DocumentError {
    fn from(error: EditorWindowError) -> Self {
        Self::EditorWindow(error)
    }
}

impl From<toml::ser::Error> for DocumentError {
    fn from(error: toml::ser::Error) -> Self {
        Self::SerializeToml(error)
    }
}

impl From<toml::de::Error> for DocumentError {
    fn from(error: toml::de::Error) -> Self {
        Self::ParseToml(error)
    }
}

impl From<toml_edit::TomlError> for DocumentError {
    fn from(error: toml_edit::TomlError) -> Self {
        Self::ParseTomlDocument(error)
    }
}

impl From<std::string::FromUtf8Error> for DocumentError {
    fn from(error: std::string::FromUtf8Error) -> Self {
        Self::InvalidUtf8(error)
    }
}

impl From<AudioBusGenError> for DocumentError {
    fn from(error: AudioBusGenError) -> Self {
        Self::AudioBusConfig(error)
    }
}

impl From<SettingsDecodeError> for DocumentError {
    fn from(error: SettingsDecodeError) -> Self {
        Self::SettingsTable(error)
    }
}

impl From<SettingsError> for DocumentError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => write!(f, "{error}"),
            Self::EditorGui(error) => write!(f, "{error}"),
            Self::UIPresentation(error) => write!(f, "{error}"),
            Self::EditorWindow(error) => write!(f, "{error}"),
            Self::MissingGui(message) => write!(f, "{message}"),
            Self::SettingsTable(error) => write!(f, "{error}"),
            Self::UnexpectedReply { route, expected, reply } => {
                write!(f, "Route '{route}' did not answer with {expected}: {reply}")
            }
            Self::InvalidBase64 { route, source } => {
                write!(f, "Route '{route}' answered bad base64: {source}")
            }
            Self::SerializeToml(error) => write!(f, "{error}"),
            Self::ParseToml(error) => write!(f, "{error}"),
            Self::ParseTomlDocument(error) => write!(f, "{error}"),
            Self::InvalidUtf8(error) => write!(f, "{error}"),
            Self::IO { path, source } => write!(f, "Could not read '{path}': {source}"),
            Self::NoProjectOpen => write!(f, "No project is open"),
            Self::MissingTypeHeader { path } => {
                write!(f, "'{path}' declares no data type in a 'type' header")
            }
            Self::SettingsRequireFieldEdits => write!(f, "Settings documents change through field edits"),
            Self::AssetsRequireTextSave => write!(f, "Asset documents change through their text"),
            Self::InvalidDocumentName { name } => write!(
                f,
                "'{name}' is not a document name: use letters, digits, spaces, '-' and '_'."
            ),
            Self::AlreadyExists { path } => write!(f, "'{path}' already exists."),
            Self::NoPanelForDataType { data_type } => {
                write!(f, "No audio panel shows data type '{data_type}'")
            }
            Self::AudioBusConfig(error) => write!(f, "{error}"),
            Self::Settings(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for DocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::EditorGui(error) => Some(error),
            Self::UIPresentation(error) => Some(error),
            Self::EditorWindow(error) => Some(error),
            Self::InvalidBase64 { source, .. } => Some(source),
            Self::SerializeToml(error) => Some(error),
            Self::ParseToml(error) => Some(error),
            Self::ParseTomlDocument(error) => Some(error),
            Self::InvalidUtf8(error) => Some(error),
            Self::IO { source, .. } => Some(source),
            Self::AudioBusConfig(error) => Some(error),
            Self::SettingsTable(error) => Some(error),
            Self::Settings(error) => Some(error),
            _ => None,
        }
    }
}
