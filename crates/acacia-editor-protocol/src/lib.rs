use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _, ser::Error as _};

#[doc(hidden)]
pub mod __private;
pub mod assets;
pub mod build;
pub mod callback;
#[cfg(unix)]
pub mod control;
pub mod editor_lock;
pub mod events;
pub mod field_path;
pub mod launcher;
pub mod routes;
pub mod startup;
pub mod viewport;

#[derive(Default)]
pub struct EditorRegistry {
    entries: std::collections::HashMap<std::any::TypeId, Box<dyn std::any::Any + Send + Sync>>,
}

/// A package editor crate compiled into this process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkedPackageEditor {
    pub plugin: &'static str,
}

impl EditorRegistry {
    pub fn add<T: Send + Sync + 'static>(&mut self, entry: T) {
        self.entries
            .entry(std::any::TypeId::of::<T>())
            .or_insert_with(|| Box::new(Vec::<T>::new()))
            .downcast_mut::<Vec<T>>()
            .expect("editor registry entry type matches its key")
            .push(entry);
    }

    pub fn entries<T: 'static>(&self) -> &[T] {
        self.entries.get(&std::any::TypeId::of::<T>()).map_or(&[], |entries| {
            entries
                .downcast_ref::<Vec<T>>()
                .expect("editor registry entry type matches its key")
        })
    }
}

static EDITOR_REGISTRY: std::sync::OnceLock<EditorRegistry> = std::sync::OnceLock::new();

pub fn install_editor_registry(registry: EditorRegistry) {
    assert!(
        EDITOR_REGISTRY.set(registry).is_ok(),
        "editor registry is already installed"
    );
}

/// Install an [`EditorRegistry`] built by `build` once per process if none is
/// installed yet.
pub fn ensure_editor_registry_with(build: impl FnOnce(&mut EditorRegistry)) {
    EDITOR_REGISTRY.get_or_init(|| {
        let mut registry = EditorRegistry::default();
        build(&mut registry);
        registry
    });
}

pub fn editor_registry() -> &'static EditorRegistry {
    EDITOR_REGISTRY.get().expect("editor registry is not installed")
}

#[cfg(test)]
#[path = "tests/editor_registry.rs"]
mod registry_tests;

#[derive(Clone, Debug, PartialEq)]
pub enum EditorHostValue {
    Null,
    Bool(bool),
    I64(i64),
    U64(u64),
    F64(f64),
    String(String),
    List(Vec<EditorHostValue>),
    Object(BTreeMap<String, EditorHostValue>),
}

impl EditorHostValue {
    pub fn from_json(value: serde_json::Value) -> Self {
        match value {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(value),
            serde_json::Value::Number(value) => {
                if let Some(value) = value.as_u64() {
                    Self::U64(value)
                } else if let Some(value) = value.as_i64() {
                    Self::I64(value)
                } else {
                    Self::F64(value.as_f64().unwrap_or_default())
                }
            }
            serde_json::Value::String(value) => Self::String(value),
            serde_json::Value::Array(values) => Self::List(values.into_iter().map(Self::from_json).collect()),
            serde_json::Value::Object(fields) => Self::Object(
                fields
                    .into_iter()
                    .map(|(name, value)| (name, Self::from_json(value)))
                    .collect(),
            ),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::U64(value) => Some(*value),
            Self::I64(value) => (*value >= 0).then_some(*value as u64),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::I64(value) => Some(*value),
            Self::U64(value) => i64::try_from(*value).ok(),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::F64(value) => Some(*value),
            Self::I64(value) => Some(*value as f64),
            Self::U64(value) => Some(*value as f64),
            _ => None,
        }
    }
}

impl Serialize for EditorHostValue {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Null => serializer.serialize_none(),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::I64(value) => serializer.serialize_i64(*value),
            Self::U64(value) => serializer.serialize_u64(*value),
            Self::F64(value) if value.is_finite() => serializer.serialize_f64(*value),
            Self::F64(_) => Err(S::Error::custom("editor host numbers must be finite JSON values")),
            Self::String(value) => serializer.serialize_str(value),
            Self::List(values) => values.serialize(serializer),
            Self::Object(fields) => fields.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for EditorHostValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        serde_json::Value::deserialize(deserializer).map(Self::from_json)
    }
}

impl From<&str> for EditorHostValue {
    fn from(value: &str) -> Self {
        Self::String(value.to_string())
    }
}

impl From<String> for EditorHostValue {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<bool> for EditorHostValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<u64> for EditorHostValue {
    fn from(value: u64) -> Self {
        Self::U64(value)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorHostRequest {
    pub api: String,
    pub arguments: BTreeMap<String, EditorHostValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<agentic::SessionTarget>,
}

impl EditorHostRequest {
    pub fn new(api: impl Into<String>) -> Self {
        Self {
            api: api.into(),
            arguments: BTreeMap::new(),
            target: None,
        }
    }

    pub fn with_argument(mut self, name: impl Into<String>, value: EditorHostValue) -> Self {
        self.arguments.insert(name.into(), value);
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum EditorHostErrorKind {
    MissingRoute,
    InvalidArguments,
    Project,
    State,
    Asset,
    Validation,
    ExternalTool,
    #[serde(rename = "Io")]
    IO,
    HostFailure,
}

impl EditorHostErrorKind {
    /// Every host error kind, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::MissingRoute,
        Self::InvalidArguments,
        Self::Project,
        Self::State,
        Self::Asset,
        Self::Validation,
        Self::ExternalTool,
        Self::IO,
        Self::HostFailure,
    ];

    /// The C# enum member name for this error kind.
    pub const fn csharp_name(self) -> &'static str {
        match self {
            Self::MissingRoute => "MissingRoute",
            Self::InvalidArguments => "InvalidArguments",
            Self::Project => "Project",
            Self::State => "State",
            Self::Asset => "Asset",
            Self::Validation => "Validation",
            Self::ExternalTool => "ExternalTool",
            Self::IO => "IO",
            Self::HostFailure => "HostFailure",
        }
    }

    /// The JSON wire string for this error kind.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::MissingRoute => "MissingRoute",
            Self::InvalidArguments => "InvalidArguments",
            Self::Project => "Project",
            Self::State => "State",
            Self::Asset => "Asset",
            Self::Validation => "Validation",
            Self::ExternalTool => "ExternalTool",
            Self::IO => "Io",
            Self::HostFailure => "HostFailure",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorHostError {
    pub kind: EditorHostErrorKind,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorHostResponse {
    pub value: Option<EditorHostValue>,
    pub error: Option<EditorHostError>,
    pub message: String,
    pub refresh_hints: Vec<String>,
}

impl<'de> Deserialize<'de> for EditorHostResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct WireResponse {
            value: serde_json::Value,
            error: serde_json::Value,
            message: String,
            refresh_hints: Vec<String>,
        }

        let response = WireResponse::deserialize(deserializer)?;
        let value = match response.value {
            serde_json::Value::Null => None,
            value => Some(EditorHostValue::from_json(value)),
        };
        let error = match response.error {
            serde_json::Value::Null => None,
            error => Some(serde_json::from_value(error).map_err(D::Error::custom)?),
        };
        Ok(Self {
            value,
            error,
            message: response.message,
            refresh_hints: response.refresh_hints,
        })
    }
}

impl EditorHostResponse {
    pub fn success(value: Option<EditorHostValue>) -> Self {
        Self {
            value,
            error: None,
            message: String::new(),
            refresh_hints: Vec::new(),
        }
    }

    pub fn error(kind: EditorHostErrorKind, message: impl Into<String>) -> Self {
        Self {
            value: None,
            error: Some(EditorHostError {
                kind,
                message: message.into(),
            }),
            message: String::new(),
            refresh_hints: Vec::new(),
        }
    }

    pub fn is_success(&self) -> bool {
        self.error.is_none()
    }
}

pub fn decode_request(json: &str) -> Result<EditorHostRequest, serde_json::Error> {
    serde_json::from_str(json)
}

pub fn encode_request(request: &EditorHostRequest) -> Result<String, serde_json::Error> {
    serde_json::to_string(request)
}

pub fn decode_response(json: &str) -> Result<EditorHostResponse, serde_json::Error> {
    serde_json::from_str(json)
}

pub fn encode_response(response: &EditorHostResponse) -> Result<String, serde_json::Error> {
    serde_json::to_string(response)
}

pub fn encode_response_or_fallback(response: &EditorHostResponse) -> String {
    encode_response(response).unwrap_or_else(|_| {
        r#"{"value":null,"error":{"kind":"HostFailure","message":"Failed to encode editor response."},"message":"","refreshHints":[]}"#.to_string()
    })
}

/// An `InvalidArguments` response carrying `message`, encoded.
pub fn session_error_json(message: &str) -> String {
    encode_response_or_fallback(&EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        message,
    ))
}

/// One or more provider or callback failure messages collected together.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", .failures.join("\n"))]
pub struct JoinedFailuresError {
    pub failures: Vec<String>,
}

impl JoinedFailuresError {
    pub fn failures(&self) -> &[String] {
        &self.failures
    }
}

/// Collects non-empty provider or callback failure messages into a single error.
pub fn join_failures(failures: Vec<String>) -> Result<(), JoinedFailuresError> {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(JoinedFailuresError { failures })
    }
}

pub mod agentic;
pub mod jobs;

#[cfg(test)]
fn initialize_editor_registry() {
    ensure_editor_registry_with(|_| {});
}
