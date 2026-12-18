//! Typed errors for the mixer editor: settings plans, standalone mixer
//! documents, live console and rack operations, and output host trials.

use std::fmt;
use std::num::{ParseFloatError, ParseIntError};

use acacia_app::{SettingsDecodeError, SettingsError};
use acacia_audio::{AudioError, AudioVoiceId};
use acacia_bindgen::audio_bus_gen::AudioBusGenError;

use acacia_audio_session_editor::catalog::CatalogError;
use acacia_audio_session_editor::document::{DocumentError, MIXER_SETTINGS_PATH};
use acacia_audio_session_editor::live::LiveError;

/// Failure when enumerating audio output devices, opening a trial output, or
/// validating an [`OutputChoice`](super::OutputChoice) or [`OutputEntry`](super::OutputEntry).
#[derive(Debug)]
pub enum OutputHostError {
    Audio(AudioError),
    Settings(SettingsError),
    NoFormatReported,
    BackendMismatch {
        device: String,
        backend: &'static str,
    },
    UnknownBackend {
        value: String,
    },
    InvalidFrames {
        what: &'static str,
        value: String,
        source: ParseIntError,
    },
    Scripted(String),
}

impl From<AudioError> for OutputHostError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl From<SettingsError> for OutputHostError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

impl fmt::Display for OutputHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Audio(error) => write!(f, "{error}"),
            Self::Settings(error) => write!(f, "{error}"),
            Self::NoFormatReported => write!(f, "The output opened but reports no format."),
            Self::BackendMismatch { device, backend } => {
                write!(f, "The device '{device}' does not belong to the backend '{backend}'.")
            }
            Self::UnknownBackend { value } => write!(f, "'{value}' is not an audio backend."),
            Self::InvalidFrames { what, value, .. } => write!(f, "'{value}' is not a {what}."),
            Self::Scripted(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for OutputHostError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Audio(error) => Some(error),
            Self::Settings(error) => Some(error),
            Self::InvalidFrames { source, .. } => Some(source),
            Self::NoFormatReported | Self::BackendMismatch { .. } | Self::UnknownBackend { .. } | Self::Scripted(_) => {
                None
            }
        }
    }
}

/// Failure when parsing or planning edits against the mixer settings file, or
/// rendering an HDR window preview.
#[derive(Debug)]
pub enum MixerPlanError {
    Catalog(CatalogError),
    Settings(SettingsError),
    BusId(AudioBusGenError),
    Toml(toml::de::Error),
    Json(serde_json::Error),
    Audio(AudioError),
    Output(OutputHostError),
    DecodeSettings(SettingsDecodeError),
    NoBusesDeclared,
    NoMasterDeclared {
        action: &'static str,
    },
    BusNotTable {
        bus: String,
    },
    MissingBus {
        bus: String,
    },
    MissingVca {
        vca: String,
    },
    UnresolvedBusId {
        bus: String,
    },
    BusStillNamed {
        bus: String,
        by: String,
    },
    VcaStillUsed {
        vca: String,
        bus: String,
    },
    InvalidSendTap {
        value: String,
    },
    MissingSend {
        index: usize,
    },
    NoSidechain {
        bus: String,
    },
    UnknownEffectKind {
        name: String,
    },
    MissingEffect {
        index: usize,
    },
    MissingBusEffect {
        bus: String,
        slot: usize,
    },
    UnknownEditableEffect {
        index: usize,
        name: String,
    },
    EffectInitFailed {
        kind: &'static str,
        source: toml::de::Error,
    },
    MissingParameter {
        kind: &'static str,
        name: String,
        available: String,
    },
    MissingEffectParameterIndex {
        kind: &'static str,
        bus: String,
        slot: usize,
        index: usize,
    },
    ParameterOutOfRange {
        name: String,
        min: String,
        max: String,
        value: f64,
    },
    InvalidBooleanParameter {
        name: String,
        value: f64,
    },
    DataParameterUnsupported {
        name: String,
    },
    LiveOnlyParameter {
        message: &'static str,
    },
    EffectSlotBound {
        parameter: String,
        bus: String,
        slot: u8,
    },
    InvalidNamedValue {
        value: String,
        kind: &'static str,
        expected: &'static str,
    },
    MissingConcurrencyGroup {
        name: String,
    },
    NonGlobalBindingScope {
        scope: String,
    },
    InvalidParameterScope {
        value: String,
    },
    EmptyParameterName,
    NonContinuousParameter {
        name: Option<String>,
    },
    MissingBindingParameter {
        name: String,
    },
    BindingParameterDrivesTarget {
        name: String,
        target: String,
    },
    BindingParameterFedByMeter {
        name: String,
        bus: String,
    },
    InvalidBindingIndex {
        what: &'static str,
        value: String,
        source: ParseIntError,
    },
    InvalidBindingTargetKind {
        kind: String,
    },
    InvalidCurvePoint {
        text: String,
    },
    InvalidCurveShape {
        value: String,
    },
    UnexpectedCurveValue {
        value: String,
    },
    MissingBinding {
        index: usize,
    },
    MissingMeter {
        index: usize,
    },
    InvalidReleaseMode {
        value: String,
    },
    NoHdrWindow {
        bus: String,
    },
    ViewMixMissingBus,
}

impl From<CatalogError> for MixerPlanError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

impl From<SettingsError> for MixerPlanError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

impl From<AudioBusGenError> for MixerPlanError {
    fn from(error: AudioBusGenError) -> Self {
        Self::BusId(error)
    }
}

impl From<toml::de::Error> for MixerPlanError {
    fn from(error: toml::de::Error) -> Self {
        Self::Toml(error)
    }
}

impl From<serde_json::Error> for MixerPlanError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<AudioError> for MixerPlanError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl From<OutputHostError> for MixerPlanError {
    fn from(error: OutputHostError) -> Self {
        Self::Output(error)
    }
}

impl From<SettingsDecodeError> for MixerPlanError {
    fn from(error: SettingsDecodeError) -> Self {
        Self::DecodeSettings(error)
    }
}

impl fmt::Display for MixerPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Catalog(error) => write!(f, "{error}"),
            Self::Settings(error) => write!(f, "{error}"),
            Self::BusId(error) => write!(f, "{error}"),
            Self::Toml(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "{error}"),
            Self::Audio(error) => write!(f, "{error}"),
            Self::Output(error) => write!(f, "{error}"),
            Self::DecodeSettings(error) => write!(f, "{error}"),
            Self::NoBusesDeclared => write!(
                f,
                "{MIXER_SETTINGS_PATH} declares no [[buses]]. Declare one there to edit the mixer."
            ),
            Self::NoMasterDeclared { action } => write!(
                f,
                "{MIXER_SETTINGS_PATH} declares no [master] table. Declare one there to {action}."
            ),
            Self::BusNotTable { bus } => write!(f, "Bus '{bus}' is not a table."),
            Self::MissingBus { bus } => write!(f, "The mixer declares no bus '{bus}'."),
            Self::MissingVca { vca } => write!(f, "The mixer declares no VCA '{vca}'."),
            Self::UnresolvedBusId { bus } => write!(f, "Bus '{bus}' resolves to no id."),
            Self::BusStillNamed { bus, by } => write!(f, "Bus '{bus}' is still named by {by}."),
            Self::VcaStillUsed { vca, bus } => write!(f, "VCA '{vca}' still controls bus '{bus}'."),
            Self::InvalidSendTap { value } => {
                write!(f, "'{value}' is not a send tap. Use PreFader or PostFader.")
            }
            Self::MissingSend { index } => write!(f, "The mixer has no send {index}."),
            Self::NoSidechain { bus } => write!(f, "Bus '{bus}' has no sidechain."),
            Self::UnknownEffectKind { name } => write!(f, "No effect is called '{name}'."),
            Self::MissingEffect { index } => write!(f, "This chain has no effect {index}."),
            Self::MissingBusEffect { bus, slot } => write!(f, "Bus '{bus}' has no effect at position {slot}."),
            Self::UnknownEditableEffect { index, name } => write!(
                f,
                "Effect {index} is '{name}', which this editor does not know. Its values stay as written."
            ),
            Self::EffectInitFailed { kind, source } => write!(f, "{kind} cannot start empty: {source}"),
            Self::MissingParameter { kind, name, available } => {
                write!(f, "{kind} has no parameter '{name}'. It has: {available}.")
            }
            Self::MissingEffectParameterIndex { kind, bus, slot, index } => {
                write!(f, "{kind} at position {slot} of '{bus}' has no parameter {index}.")
            }
            Self::ParameterOutOfRange { name, min, max, value } => {
                write!(f, "{name} runs from {min} to {max}, and {value} is outside it.")
            }
            Self::InvalidBooleanParameter { name, value } => {
                write!(f, "{name} is on or off: 1 or 0, not {value}.")
            }
            Self::DataParameterUnsupported { name } => {
                write!(f, "{name} holds data no control here writes.")
            }
            Self::LiveOnlyParameter { message } => write!(f, "{message}"),
            Self::EffectSlotBound { parameter, bus, slot } => write!(
                f,
                "A bus binding from '{parameter}' writes effect {slot} of '{bus}', which this would \
                 move. Remove the binding first."
            ),
            Self::InvalidNamedValue { value, kind, expected } => {
                write!(f, "'{value}' is not {kind}: {expected}.")
            }
            Self::MissingConcurrencyGroup { name } => {
                write!(f, "The mixer declares no concurrency group '{name}'.")
            }
            Self::NonGlobalBindingScope { scope } => write!(
                f,
                "A bus binding must read a global parameter: bus state is shared by every \
                 instance, so a parameter of each {scope} has no one value to write."
            ),
            Self::InvalidParameterScope { value } => {
                write!(f, "'{value}' is not a parameter scope: global, instance, or owner.")
            }
            Self::EmptyParameterName => write!(f, "Name the parameter."),
            Self::NonContinuousParameter { name: None } => write!(f, "This page writes continuous parameters."),
            Self::NonContinuousParameter { name: Some(name) } => write!(
                f,
                "Parameter '{name}' is not continuous, so it stays as the file wrote it."
            ),
            Self::MissingBindingParameter { name } => write!(f, "The table declares no parameter '{name}'."),
            Self::BindingParameterDrivesTarget { name, target } => {
                write!(f, "Parameter '{name}' still drives the {target}.")
            }
            Self::BindingParameterFedByMeter { name, bus } => {
                write!(f, "Parameter '{name}' is still fed by the meter on '{bus}'.")
            }
            Self::InvalidBindingIndex { what, value, .. } => write!(f, "'{value}' is not {what}."),
            Self::InvalidBindingTargetKind { kind } => {
                write!(
                    f,
                    "'{kind}' is not something a binding writes: volume, send, or effect."
                )
            }
            Self::InvalidCurvePoint { text } => write!(f, "'{text}' is not parameter=value."),
            Self::InvalidCurveShape { value } => {
                write!(
                    f,
                    "'{value}' is not a curve: linear, log, exponential, s_curve, or constant."
                )
            }
            Self::UnexpectedCurveValue { value } => write!(f, "A curve wrote {value}."),
            Self::MissingBinding { index } => write!(f, "The table has no binding {index}."),
            Self::MissingMeter { index } => write!(f, "The table has no meter {index}."),
            Self::InvalidReleaseMode { value } => {
                write!(f, "'{value}' is not a release mode: exponential or linear.")
            }
            Self::NoHdrWindow { bus } => write!(f, "Bus '{bus}' has no HDR window."),
            Self::ViewMixMissingBus => write!(f, "The window's mix lost its bus."),
        }
    }
}

impl std::error::Error for MixerPlanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Catalog(error) => Some(error),
            Self::Settings(error) => Some(error),
            Self::BusId(error) => Some(error),
            Self::Toml(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Audio(error) => Some(error),
            Self::Output(error) => Some(error),
            Self::DecodeSettings(error) => Some(error),
            Self::EffectInitFailed { source, .. } => Some(source),
            Self::InvalidBindingIndex { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Failure when editing or auditioning standalone audio documents (snapshots,
/// state groups, and voice effect chains).
#[derive(Debug)]
pub enum MixerDocumentError {
    Document(DocumentError),
    Catalog(CatalogError),
    Plan(MixerPlanError),
    Toml(toml::de::Error),
    Audio(AudioError),
    MissingBusVolume { index: usize },
    MissingEffectValue { index: usize },
    MissingBusEffect { bus: String, slot: usize },
    NonFloatParameter { name: String },
    ParameterIndexOverflow { name: String },
    InvalidAuditionWeight { weight: f32 },
    EmptyAudition,
    MissingBus { bus: String },
    MissingState { name: String },
    CannotRemoveDefaultState { name: String },
    StateUsedByTransitions { name: String, transitions: String },
    MissingTransition { from: String, to: String },
    InvalidFadeSeconds { value: String, source: ParseFloatError },
    InvalidFadeShape { value: String, expected: &'static str },
    VoiceChainLimitReached { limit: usize },
    EmptyProcessorName,
    MissingVoiceEffect { index: usize },
    MissingVoiceEffectTable { index: usize },
    MissingEffectBand { index: usize, band: usize },
    InvalidTopBand { index: usize },
    NonNumericVoiceParameter { name: String },
    DataNotNumeric,
    ProcessorUnchecked { processor: String },
    ProcessorMissing { processor: String },
    MissingProcessorParameter { processor: String, name: String },
    InvalidParametersList,
}

impl From<DocumentError> for MixerDocumentError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<CatalogError> for MixerDocumentError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

impl From<MixerPlanError> for MixerDocumentError {
    fn from(error: MixerPlanError) -> Self {
        Self::Plan(error)
    }
}

impl From<toml::de::Error> for MixerDocumentError {
    fn from(error: toml::de::Error) -> Self {
        Self::Toml(error)
    }
}

impl From<AudioError> for MixerDocumentError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl fmt::Display for MixerDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => write!(f, "{error}"),
            Self::Catalog(error) => write!(f, "{error}"),
            Self::Plan(error) => write!(f, "{error}"),
            Self::Toml(error) => write!(f, "{error}"),
            Self::Audio(error) => write!(f, "{error}"),
            Self::MissingBusVolume { index } => write!(f, "This snapshot has no bus volume {index}."),
            Self::MissingEffectValue { index } => write!(f, "This snapshot has no effect value {index}."),
            Self::MissingBusEffect { bus, slot } => write!(f, "{bus} has no effect {slot}."),
            Self::NonFloatParameter { name } => write!(f, "{name} is not a number a snapshot can hold."),
            Self::ParameterIndexOverflow { name } => {
                write!(f, "{name} has no place a snapshot can name.")
            }
            Self::InvalidAuditionWeight { weight } => {
                write!(f, "A weight runs above 0 up to 1, and {weight} is outside it.")
            }
            Self::EmptyAudition => write!(f, "Nothing to audition: these snapshots hold no entries."),
            Self::MissingBus { bus } => write!(f, "The mixer declares no bus '{bus}'."),
            Self::MissingState { name } => write!(f, "This group has no state '{name}'."),
            Self::CannotRemoveDefaultState { name } => {
                write!(
                    f,
                    "'{name}' is the default state. Make another state the default first."
                )
            }
            Self::StateUsedByTransitions { name, transitions } => {
                write!(f, "Transitions use '{name}': {transitions}. Remove them first.")
            }
            Self::MissingTransition { from, to } => write!(f, "The table has no transition {from} to {to}."),
            Self::InvalidFadeSeconds { value, .. } => write!(f, "'{value}' is not a time in seconds."),
            Self::InvalidFadeShape { value, expected } => {
                write!(f, "'{value}' is not a fade shape: {expected}.")
            }
            Self::VoiceChainLimitReached { limit } => write!(f, "A chain runs at most {limit} effects."),
            Self::EmptyProcessorName => write!(f, "Name the registered processor to add."),
            Self::MissingVoiceEffect { index } => write!(f, "This chain has no effect {index}."),
            Self::MissingVoiceEffectTable { index } => write!(f, "Effect {index} holds no effect table."),
            Self::MissingEffectBand { index, band } => write!(f, "Effect {index} holds no band {band}."),
            Self::InvalidTopBand { index } => write!(f, "Effect {index} holds a top band that is no table."),
            Self::NonNumericVoiceParameter { name } => {
                write!(f, "{name} is not a number this chain writes.")
            }
            Self::DataNotNumeric => write!(f, "Data is not written from a number."),
            Self::ProcessorUnchecked { processor } => write!(
                f,
                "{processor} was not checked: no game answered, so its parameters are unknown. \
                 Its values stay as written."
            ),
            Self::ProcessorMissing { processor } => write!(
                f,
                "{processor} is missing from the game, so its parameters are unknown. Its values stay as written."
            ),
            Self::MissingProcessorParameter { processor, name } => {
                write!(f, "{processor} has no parameter '{name}'.")
            }
            Self::InvalidParametersList => write!(f, "This effect's parameters are not a list."),
        }
    }
}

impl std::error::Error for MixerDocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Document(error) => Some(error),
            Self::Catalog(error) => Some(error),
            Self::Plan(error) => Some(error),
            Self::Toml(error) => Some(error),
            Self::Audio(error) => Some(error),
            Self::InvalidFadeSeconds { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Failure when driving a playing game through [`MixSource`](super::MixSource),
/// [`Console`](super::Console), [`LiveRack`](super::LiveRack), or live sync
/// commands.
#[derive(Debug)]
pub enum LiveMixError {
    Live(LiveError),
    Catalog(CatalogError),
    Plan(MixerPlanError),
    Audio(AudioError),
    Json(serde_json::Error),
    EffectInitFailed {
        kind: &'static str,
        source: toml::de::Error,
    },
    NoGame {
        detail: Option<&'static str>,
    },
    GameRefused(String),
    InvalidVoiceNumber {
        value: String,
        source: ParseIntError,
    },
    MissingBus {
        bus: String,
    },
    MissingVoice {
        voice: AudioVoiceId,
    },
    MissingEffect {
        index: usize,
    },
    NoEffectSelected,
    StaleEffectSelection,
    MissingParameter {
        kind: &'static str,
        name: String,
    },
}

impl From<AudioError> for LiveMixError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl From<LiveError> for LiveMixError {
    fn from(error: LiveError) -> Self {
        Self::Live(error)
    }
}

impl From<CatalogError> for LiveMixError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

impl From<MixerPlanError> for LiveMixError {
    fn from(error: MixerPlanError) -> Self {
        Self::Plan(error)
    }
}

impl From<serde_json::Error> for LiveMixError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl fmt::Display for LiveMixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Live(error) => write!(f, "{error}"),
            Self::Catalog(error) => write!(f, "{error}"),
            Self::Plan(error) => write!(f, "{error}"),
            Self::Audio(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "{error}"),
            Self::EffectInitFailed { kind, source } => write!(f, "{kind} cannot start empty: {source}"),
            Self::NoGame { detail: None } => write!(f, "No game is playing."),
            Self::NoGame { detail: Some(detail) } => write!(f, "No game is playing: {detail}"),
            Self::GameRefused(message) => write!(f, "{message}"),
            Self::InvalidVoiceNumber { value, .. } => write!(f, "'{value}' is not a voice number."),
            Self::MissingBus { bus } => write!(f, "The game has no bus '{bus}'."),
            Self::MissingVoice { voice } => write!(f, "The game has no voice {}.", voice.0),
            Self::MissingEffect { index } => write!(f, "That chain plays no effect {index}."),
            Self::NoEffectSelected => write!(f, "Select an effect of the game first."),
            Self::StaleEffectSelection => {
                write!(f, "The game no longer plays the selected effect. Select again.")
            }
            Self::MissingParameter { kind, name } => write!(f, "{kind} has no parameter '{name}'."),
        }
    }
}

impl std::error::Error for LiveMixError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Live(error) => Some(error),
            Self::Catalog(error) => Some(error),
            Self::Plan(error) => Some(error),
            Self::Audio(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::EffectInitFailed { source, .. } => Some(source),
            Self::InvalidVoiceNumber { source, .. } => Some(source),
            Self::NoGame { .. }
            | Self::GameRefused(_)
            | Self::MissingBus { .. }
            | Self::MissingVoice { .. }
            | Self::MissingEffect { .. }
            | Self::NoEffectSelected
            | Self::StaleEffectSelection
            | Self::MissingParameter { .. } => None,
        }
    }
}
