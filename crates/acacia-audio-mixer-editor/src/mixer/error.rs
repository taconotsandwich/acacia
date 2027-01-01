//! Typed errors for the mixer editor: settings plans, standalone mixer
//! documents, live console and rack operations, and output host trials.

use acacia_audio::engine::RawId as _;
use std::num::{ParseFloatError, ParseIntError};

use acacia_app::{SettingsDecodeError, SettingsError};
use acacia_audio::{AudioError, AudioVoiceId};
use acacia_bindgen::audio_bus_gen::AudioBusGenError;

use acacia_audio_session_editor::catalog::CatalogError;
use acacia_audio_session_editor::document::{DocumentError, MIXER_SETTINGS_PATH};
use acacia_audio_session_editor::live::LiveError;

/// Failure when enumerating audio output devices, opening a trial output, or
/// validating an [`OutputChoice`](super::OutputChoice) or [`OutputEntry`](super::OutputEntry).
#[derive(Debug, thiserror::Error)]
pub enum OutputHostError {
    #[error("{0}")]
    Audio(#[from] AudioError),
    #[error("{0}")]
    Settings(#[from] SettingsError),
    #[error("The output opened but reports no format.")]
    NoFormatReported,
    #[error("The device '{device}' does not belong to the backend '{backend}'.")]
    BackendMismatch { device: String, backend: &'static str },
    #[error("'{value}' is not an audio backend.")]
    UnknownBackend { value: String },
    #[error("'{value}' is not a {what}.")]
    InvalidFrames {
        what: &'static str,
        value: String,
        #[source]
        source: ParseIntError,
    },
    #[error("{0}")]
    Scripted(String),
}

/// Failure when parsing or planning edits against the mixer settings file, or
/// rendering an HDR window preview.
#[derive(Debug, thiserror::Error)]
pub enum MixerPlanError {
    #[error("{0}")]
    Catalog(#[from] CatalogError),
    #[error("{0}")]
    Settings(#[from] SettingsError),
    #[error("{0}")]
    AudioBusId(#[from] AudioBusGenError),
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Audio(#[from] AudioError),
    #[error("{0}")]
    Output(#[from] OutputHostError),
    #[error("{0}")]
    DecodeSettings(#[from] SettingsDecodeError),
    #[error("{MIXER_SETTINGS_PATH} declares no [[buses]]. Declare one there to edit the mixer.")]
    NoBusesDeclared,
    #[error("{MIXER_SETTINGS_PATH} declares no [master] table. Declare one there to {action}.")]
    NoMasterDeclared { action: &'static str },
    #[error("Bus '{bus}' is not a table.")]
    BusNotTable { bus: String },
    #[error("The mixer declares no bus '{bus}'.")]
    MissingBus { bus: String },
    #[error("The mixer declares no VCA '{vca}'.")]
    MissingVca { vca: String },
    #[error("Bus '{bus}' resolves to no id.")]
    UnresolvedBusId { bus: String },
    #[error("Bus '{bus}' is still named by {by}.")]
    BusStillNamed { bus: String, by: String },
    #[error("VCA '{vca}' still controls bus '{bus}'.")]
    VcaStillUsed { vca: String, bus: String },
    #[error("'{value}' is not a send tap. Use PreFader or PostFader.")]
    InvalidSendTap { value: String },
    #[error("The mixer has no send {index}.")]
    MissingSend { index: usize },
    #[error("Bus '{bus}' has no sidechain.")]
    NoSidechain { bus: String },
    #[error("No effect is called '{name}'.")]
    UnknownEffectKind { name: String },
    #[error("This chain has no effect {index}.")]
    MissingEffect { index: usize },
    #[error("Bus '{bus}' has no effect at position {slot}.")]
    MissingBusEffect { bus: String, slot: usize },
    #[error("Effect {index} is '{name}', which this editor does not know. Its values stay as written.")]
    UnknownEditableEffect { index: usize, name: String },
    #[error("{kind} cannot start empty: {source}")]
    EffectInitFailed {
        kind: &'static str,
        #[source]
        source: toml::de::Error,
    },
    #[error("{kind} has no parameter '{name}'. It has: {available}.")]
    MissingParameter {
        kind: &'static str,
        name: String,
        available: String,
    },
    #[error("{kind} at position {slot} of '{bus}' has no parameter {index}.")]
    MissingEffectParameterIndex {
        kind: &'static str,
        bus: String,
        slot: usize,
        index: usize,
    },
    #[error("{name} runs from {min} to {max}, and {value} is outside it.")]
    ParameterOutOfRange {
        name: String,
        min: String,
        max: String,
        value: f64,
    },
    #[error("{name} is on or off: 1 or 0, not {value}.")]
    InvalidBooleanParameter { name: String, value: f64 },
    #[error("{name} holds data no control here writes.")]
    DataParameterUnsupported { name: String },
    #[error("{message}")]
    LiveOnlyParameter { message: &'static str },
    #[error(
        "A bus binding from '{parameter}' writes effect {slot} of '{bus}', which this would \
         move. Remove the binding first."
    )]
    EffectSlotBound { parameter: String, bus: String, slot: u8 },
    #[error("'{value}' is not {kind}: {expected}.")]
    InvalidNamedValue {
        value: String,
        kind: &'static str,
        expected: &'static str,
    },
    #[error("The mixer declares no concurrency group '{name}'.")]
    MissingConcurrencyGroup { name: String },
    #[error(
        "A bus binding must read a global parameter: bus state is shared by every \
         instance, so a parameter of each {scope} has no one value to write."
    )]
    NonGlobalBindingScope { scope: String },
    #[error("'{value}' is not a parameter scope: global, instance, or owner.")]
    InvalidParameterScope { value: String },
    #[error("Name the parameter.")]
    EmptyParameterName,
    #[error("{}", non_continuous_message(.name.as_deref()))]
    NonContinuousParameter { name: Option<String> },
    #[error("The table declares no parameter '{name}'.")]
    MissingBindingParameter { name: String },
    #[error("Parameter '{name}' still drives the {target}.")]
    BindingParameterDrivesTarget { name: String, target: String },
    #[error("Parameter '{name}' is still fed by the meter on '{bus}'.")]
    BindingParameterFedByMeter { name: String, bus: String },
    #[error("'{value}' is not {what}.")]
    InvalidBindingIndex {
        what: &'static str,
        value: String,
        #[source]
        source: ParseIntError,
    },
    #[error("'{kind}' is not something a binding writes: volume, send, or effect.")]
    InvalidBindingTargetKind { kind: String },
    #[error("'{text}' is not parameter=value.")]
    InvalidCurvePoint { text: String },
    #[error("'{value}' is not a curve: linear, ease_in, ease_out, s_curve, log, exponential or constant.")]
    InvalidCurveShape { value: String },
    #[error("A curve wrote {value}.")]
    UnexpectedCurveValue { value: String },
    #[error("The table has no binding {index}.")]
    MissingBinding { index: usize },
    #[error("The table has no meter {index}.")]
    MissingMeter { index: usize },
    #[error("'{value}' is not a release mode: exponential or linear.")]
    InvalidReleaseMode { value: String },
    #[error("Bus '{bus}' has no HDR window.")]
    NoHdrWindow { bus: String },
    #[error("The window's mix lost its bus.")]
    ViewMixMissingBus,
}

fn non_continuous_message(name: Option<&str>) -> String {
    match name {
        None => "This page writes continuous parameters.".to_owned(),
        Some(name) => format!("Parameter '{name}' is not continuous, so it stays as the file wrote it."),
    }
}

/// Failure when editing or auditioning standalone audio documents (snapshots,
/// state groups, and voice effect chains).
#[derive(Debug, thiserror::Error)]
pub enum MixerDocumentError {
    #[error("{0}")]
    Document(#[from] DocumentError),
    #[error("{0}")]
    Catalog(#[from] CatalogError),
    #[error("{0}")]
    Plan(#[from] MixerPlanError),
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("{0}")]
    Audio(#[from] AudioError),
    #[error("This snapshot has no bus volume {index}.")]
    MissingBusVolume { index: usize },
    #[error("This snapshot has no effect value {index}.")]
    MissingEffectValue { index: usize },
    #[error("{bus} has no effect {slot}.")]
    MissingBusEffect { bus: String, slot: usize },
    #[error("{name} is not a number a snapshot can hold.")]
    NonFloatParameter { name: String },
    #[error("{name} has no place a snapshot can name.")]
    ParameterIndexOverflow { name: String },
    #[error("A weight runs above 0 up to 1, and {weight} is outside it.")]
    InvalidAuditionWeight { weight: f32 },
    #[error("Nothing to audition: these snapshots hold no entries.")]
    EmptyAudition,
    #[error("The mixer declares no bus '{bus}'.")]
    MissingBus { bus: String },
    #[error("This group has no state '{name}'.")]
    MissingState { name: String },
    #[error("'{name}' is the default state. Make another state the default first.")]
    CannotRemoveDefaultState { name: String },
    #[error("Transitions use '{name}': {transitions}. Remove them first.")]
    StateUsedByTransitions { name: String, transitions: String },
    #[error("The table has no transition {from} to {to}.")]
    MissingTransition { from: String, to: String },
    #[error("'{value}' is not a time in seconds.")]
    InvalidFadeSeconds {
        value: String,
        #[source]
        source: ParseFloatError,
    },
    #[error("'{value}' is not a fade shape: {expected}.")]
    InvalidFadeShape { value: String, expected: &'static str },
    #[error("A chain runs at most {limit} effects.")]
    VoiceChainLimitReached { limit: usize },
    #[error("Name the registered processor to add.")]
    EmptyProcessorName,
    #[error("This chain has no effect {index}.")]
    MissingVoiceEffect { index: usize },
    #[error("Effect {index} holds no effect table.")]
    MissingVoiceEffectTable { index: usize },
    #[error("Effect {index} holds no band {band}.")]
    MissingEffectBand { index: usize, band: usize },
    #[error("Effect {index} holds a top band that is no table.")]
    InvalidTopBand { index: usize },
    #[error("{name} is not a number this chain writes.")]
    NonNumericVoiceParameter { name: String },
    #[error("Data is not written from a number.")]
    DataNotNumeric,
    #[error(
        "{processor} was not checked: no game answered, so its parameters are unknown. \
         Its values stay as written."
    )]
    ProcessorUnchecked { processor: String },
    #[error("{processor} is missing from the game, so its parameters are unknown. Its values stay as written.")]
    ProcessorMissing { processor: String },
    #[error("{processor} has no parameter '{name}'.")]
    MissingProcessorParameter { processor: String, name: String },
    #[error("This effect's parameters are not a list.")]
    InvalidParametersList,
}

/// Failure when driving a playing game through [`MixSource`](super::MixSource),
/// [`Console`](super::Console), [`LiveRack`](super::LiveRack), or live sync
/// commands.
#[derive(Debug, thiserror::Error)]
pub enum LiveMixError {
    #[error("{0}")]
    Live(#[from] LiveError),
    #[error("{0}")]
    Catalog(#[from] CatalogError),
    #[error("{0}")]
    Plan(#[from] MixerPlanError),
    #[error("{0}")]
    Audio(#[from] AudioError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{kind} cannot start empty: {source}")]
    EffectInitFailed {
        kind: &'static str,
        #[source]
        source: toml::de::Error,
    },
    #[error("No game is playing{}", no_game_ending(*.detail))]
    NoGame { detail: Option<&'static str> },
    #[error("{0}")]
    GameRefused(String),
    #[error("'{value}' is not a voice number.")]
    InvalidVoiceNumber {
        value: String,
        #[source]
        source: ParseIntError,
    },
    #[error("The game has no bus '{bus}'.")]
    MissingBus { bus: String },
    #[error("The game has no voice {}.", .voice.raw())]
    MissingVoice { voice: AudioVoiceId },
    #[error("That chain plays no effect {index}.")]
    MissingEffect { index: usize },
    #[error("Select an effect of the game first.")]
    NoEffectSelected,
    #[error("The game no longer plays the selected effect. Select again.")]
    StaleEffectSelection,
    #[error("{kind} has no parameter '{name}'.")]
    MissingParameter { kind: &'static str, name: String },
}

fn no_game_ending(detail: Option<&str>) -> String {
    match detail {
        None => ".".to_owned(),
        Some(detail) => format!(": {detail}"),
    }
}
