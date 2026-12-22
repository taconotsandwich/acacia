use acacia_app::{SettingsDecodeError, SettingsError};
use acacia_bindgen::audio_bus_gen::AudioBusGenError;
use acacia_editor_rs::{EditorContextError, EditorDomError, EditorGuiError, EditorWindowError};

/// Failure when reading, writing, staging, or presenting an editor audio document.
#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("{0}")]
    EditorGui(#[from] EditorGuiError),
    #[error("{0}")]
    EditorDom(#[from] EditorDomError),
    #[error("{0}")]
    EditorWindow(#[from] EditorWindowError),
    #[error("Route '{route}' did not answer with {expected}: {reply}")]
    UnexpectedReply {
        route: &'static str,
        expected: &'static str,
        reply: String,
    },
    #[error("Route '{route}' answered bad base64: {source}")]
    InvalidBase64 {
        route: &'static str,
        #[source]
        source: base64::DecodeError,
    },
    #[error("{0}")]
    SerializeToml(#[from] toml::ser::Error),
    #[error("{0}")]
    ParseToml(#[from] toml::de::Error),
    #[error("{0}")]
    ParseTomlDocument(#[from] toml_edit::TomlError),
    #[error("{0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
    #[error("Could not read '{path}': {source}")]
    IO {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("No project is open")]
    NoProjectOpen,
    #[error("'{path}' declares no data type in a 'type' header")]
    MissingTypeHeader { path: String },
    #[error("Settings documents change through field edits")]
    SettingsRequireFieldEdits,
    #[error("Asset documents change through their text")]
    AssetsRequireTextSave,
    #[error("'{name}' is not a document name: use letters, digits, spaces, '-' and '_'.")]
    InvalidDocumentName { name: String },
    #[error("'{path}' already exists.")]
    AlreadyExists { path: String },
    #[error("{0}")]
    MissingGui(String),
    #[error("No audio panel shows data type '{data_type}'")]
    NoPanelForDataType { data_type: String },
    #[error("{0}")]
    AudioBusConfig(#[from] AudioBusGenError),
    #[error("{0}")]
    SettingsTable(#[from] SettingsDecodeError),
    #[error("{0}")]
    Settings(#[from] SettingsError),
}
