//! Which backend decodes a clip, decided per device rather than per target.
//!
//! With one decoder the choice was a compile-time detail. With four it is not:
//! AV1 hardware decode cannot be inferred from the target triple. It begins at
//! NVIDIA RTX 30, AMD RDNA2, and Intel Tiger Lake, and the RX 6500 XT is RDNA2
//! with the media engine cut out of the die -- so an architecture test is
//! already wrong on shipped hardware. Apple exposes no AV1 decoder at all below
//! M3, hardware or software. Driver and browser support move independently of
//! both. The only answer that holds is to ask the device.
//!
//! So the registry probes, in preference order, and takes the first backend
//! that says yes. A software decoder that runs everywhere sits at the end of
//! that order and is never removed from it: hardware is an optimisation here,
//! never the capability answer.
//!
//! Two properties matter as much as the choice itself. **Every decline is
//! recorded**, so "why is this machine on the software path?" is answerable
//! from data rather than from logs. And **the choice is forceable**, which is
//! what makes a conformance run meaningful -- a forced backend that fails must
//! fail, not quietly fall through to the one backend that always works.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fmt;
use std::sync::Arc;

use super::budget::DecodeThreads;
use super::{VideoDecoder, VideoError};
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use crate::source::VideoSource;

/// Version of the stable backend capability identifier table.
pub const VIDEO_BACKEND_CAPABILITY_IDENTIFIERS_V1: u32 = 1;

/// Names a decode backend.
///
/// `#[non_exhaustive]`: backends are added over the life of the contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum BackendId {
    /// Software AV1 and Opus. Runs on every device and is the terminal
    /// fallback the others degrade to.
    Av1Software,
    /// `VK_KHR_video_decode_av1`, on Windows and Linux.
    Vulkan,
    /// `VTDecompressionSession`, on macOS and iOS from M3 onward.
    VideoToolbox,
    /// The browser's own `VideoDecoder`.
    WebCodecs,
}

impl BackendId {
    /// The name used in settings, environment overrides, and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Av1Software => "av1-software",
            Self::Vulkan => "vulkan",
            Self::VideoToolbox => "videotoolbox",
            Self::WebCodecs => "webcodecs",
        }
    }

    /// The value that crosses the ABI. Stable for the life of the contract.
    ///
    /// Zero is deliberately unused, so a zeroed struct reads as "no backend"
    /// rather than as software AV1. A failure that happened before a backend
    /// was chosen genuinely has none.
    pub fn code(self) -> u8 {
        match self {
            Self::Av1Software => 1,
            Self::Vulkan => 2,
            Self::VideoToolbox => 3,
            Self::WebCodecs => 4,
        }
    }

    /// Every name [`BackendId::as_str`] can produce, for parsing and for
    /// telling a person what they could have written instead.
    pub const ALL: &'static [BackendId] = &[
        Self::Av1Software,
        Self::Vulkan,
        Self::VideoToolbox,
        Self::WebCodecs,
    ];
}

impl fmt::Display for BackendId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a backend cannot serve a request.
///
/// Structured rather than a backend error string, because the importer has to
/// turn this into a message a person can act on, and the Lane 4 state snapshot
/// has to publish it across the ABI.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unsupported {
    /// This backend does not decode that video codec.
    Codec(VideoCodec),
    /// This backend cannot demux that container.
    Container(VideoContainer),
    /// This backend does not decode that audio codec, and audio was asked for.
    AudioCodec(VideoAudioCodec),
    /// Larger than the backend's decoder can accept.
    Resolution {
        width: u32,
        height: u32,
        max_width: u32,
        max_height: u32,
    },
    /// Compiled in, but this device has no decoder for it: no hardware, a
    /// driver that does not expose the extension, or a browser that says no.
    NoDeviceSupport(String),
    /// Compiled in and switched off, because its conformance suite has not run
    /// on this class of device. Not a device answer -- a policy one.
    Disabled,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec(codec) => write!(f, "does not decode {codec}"),
            Self::Container(container) => write!(f, "does not demux {container}"),
            Self::AudioCodec(codec) => write!(f, "does not decode {codec} audio"),
            Self::Resolution {
                width,
                height,
                max_width,
                max_height,
            } => write!(f, "{width}x{height} exceeds {max_width}x{max_height}"),
            Self::NoDeviceSupport(detail) => write!(f, "unavailable on this device: {detail}"),
            Self::Disabled => f.write_str("switched off pending hardware conformance"),
        }
    }
}

/// What a backend is being asked to decode.
///
/// Built from a clip's already-probed metadata, so probing costs no I/O.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DecodeRequest {
    pub codec: VideoCodec,
    pub container: VideoContainer,
    pub width: u32,
    pub height: u32,
    /// The container's audio codec, when it has one.
    pub audio: Option<VideoAudioCodec>,
}

impl DecodeRequest {
    pub fn new(codec: VideoCodec, container: VideoContainer, width: u32, height: u32) -> Self {
        Self {
            codec,
            container,
            width,
            height,
            audio: None,
        }
    }

    /// Ask for audio as well, naming the codec the container carries.
    pub fn with_audio(mut self, codec: Option<VideoAudioCodec>) -> Self {
        self.audio = codec;
        self
    }
}

/// How to open the decoder, once a backend has been chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DecodeOptions {
    /// How many OS threads this decoder may create for itself.
    ///
    /// Every decoder here defaults to one thread per logical processor when
    /// told nothing, and does that per decoder, so this is not an optimisation
    /// knob -- it is the difference between a bounded process and one whose
    /// thread count multiplies by the number of video elements in a document.
    /// See [`crate::decode::budget`].
    pub threads: DecodeThreads,
}

/// One decode backend: what it is, whether it can serve a request, and how to
/// open a decoder from it.
///
/// `Send + Sync` because the registry is shared: a backend is asked to open
/// decoders from whichever thread starts a surface.
pub trait DecodeBackend: Send + Sync {
    fn id(&self) -> BackendId;

    /// Whether this backend can serve `request` on this device.
    ///
    /// Answered without opening the source. A backend whose real answer is
    /// only known by opening should accept here and fail at [`Self::open`];
    /// the registry treats that as a fallback rather than a hard failure.
    fn probe(&self, request: &DecodeRequest) -> Result<(), Unsupported>;

    fn open(
        &self,
        source: Arc<dyn VideoSource>,
        options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError>;

    /// Whether this is the backend everything else degrades to.
    ///
    /// Exactly one backend in a registry answers `true`, and it is last in
    /// preference order. That is what makes "the registry may fail to find
    /// hardware, never to produce a decoder" a checkable property rather than
    /// an intention.
    fn is_terminal(&self) -> bool {
        false
    }
}

/// Why one backend was not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declined {
    pub backend: BackendId,
    pub reason: DeclineReason,
}

impl fmt::Display for Declined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.backend, self.reason)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeclineReason {
    /// Said no before anything was opened.
    Probe(Unsupported),
    /// Said yes, then failed to open. This is the case a terminal fallback
    /// exists for, and it is worth distinguishing: a backend that probes
    /// optimistically and fails often is a bug, not a device limit.
    OpenFailed(String),
}

impl fmt::Display for DeclineReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Probe(reason) => write!(f, "{reason}"),
            Self::OpenFailed(error) => write!(f, "failed to open: {error}"),
        }
    }
}

/// Which backend served a request, and what the others said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub chosen: BackendId,
    /// Every backend ahead of the chosen one, in preference order, with the
    /// reason it was passed over.
    pub declined: Vec<Declined>,
}

impl fmt::Display for Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.chosen)?;
        if !self.declined.is_empty() {
            f.write_str(" (after ")?;
            for (index, declined) in self.declined.iter().enumerate() {
                if index > 0 {
                    f.write_str("; ")?;
                }
                write!(f, "{declined}")?;
            }
            f.write_str(")")?;
        }
        Ok(())
    }
}

/// What the registry is allowed to choose from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendPolicy {
    enabled: BTreeSet<BackendId>,
    forced: Option<BackendId>,
}

impl BackendPolicy {
    /// Switch a backend on.
    ///
    /// Off is the default for everything except the terminal fallback: a
    /// hardware backend ships behind this until its conformance suite has run
    /// on that class of device. Deferring the evidence is fine; defaulting to
    /// unvalidated code on the path every player takes is not.
    pub fn enable(mut self, backend: BackendId) -> Self {
        self.enabled.insert(backend);
        self
    }

    /// Use exactly this backend, with no fallback.
    ///
    /// Forcing implies enabling. It also **removes the fallback guarantee on
    /// purpose**: a conformance run that silently completed on the software
    /// decoder would report the hardware backend as passing, so a forced
    /// backend that fails has to fail.
    pub fn force(mut self, backend: BackendId) -> Self {
        self.enabled.insert(backend);
        self.forced = Some(backend);
        self
    }

    pub fn forced(&self) -> Option<BackendId> {
        self.forced
    }

    /// Whether the registry may consider `backend`. The terminal fallback is
    /// always allowed unless something else was forced.
    pub fn allows(&self, backend: BackendId, terminal: bool) -> bool {
        match self.forced {
            Some(forced) => forced == backend,
            None => terminal || self.enabled.contains(&backend),
        }
    }
}

/// A backend list that satisfies the registry's invariants.
pub struct BackendRegistry {
    backends: Vec<Arc<dyn DecodeBackend>>,
    policy: BackendPolicy,
}

/// Names the backends this build carries and what the policy allows, which is
/// the first thing a device report has to state.
impl fmt::Debug for BackendRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackendRegistry")
            .field("backends", &self.ids())
            .field("policy", &self.policy)
            .finish()
    }
}

/// Why a backend list is not a usable registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    /// Nothing to degrade to.
    NoTerminalBackend,
    SeveralTerminalBackends(Vec<BackendId>),
    /// A terminal backend that is not last would shadow the backends after it,
    /// since it accepts everything the others would have been asked about.
    TerminalBackendNotLast(BackendId),
    DuplicateBackend(BackendId),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTerminalBackend => {
                f.write_str("no terminal backend: nothing for the others to degrade to")
            }
            Self::SeveralTerminalBackends(ids) => {
                f.write_str("several terminal backends: ")?;
                for (index, id) in ids.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{id}")?;
                }
                Ok(())
            }
            Self::TerminalBackendNotLast(id) => {
                write!(f, "terminal backend {id} is not last in preference order")
            }
            Self::DuplicateBackend(id) => write!(f, "backend {id} registered twice"),
        }
    }
}

impl std::error::Error for RegistryError {}

/// Why no decoder could be produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionError {
    /// Every backend the policy allowed declined, each for the reason given.
    NoBackend(Vec<Declined>),
    /// A backend was forced that this build does not carry.
    UnknownForcedBackend(BackendId),
}

impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBackend(declined) => {
                f.write_str("no decode backend accepted the clip")?;
                for entry in declined {
                    write!(f, "; {entry}")?;
                }
                Ok(())
            }
            Self::UnknownForcedBackend(id) => {
                write!(f, "forced backend {id} is not compiled into this build")
            }
        }
    }
}

impl std::error::Error for SelectionError {}

impl From<SelectionError> for VideoError {
    fn from(error: SelectionError) -> Self {
        VideoError::Unsupported(error.to_string())
    }
}

impl BackendRegistry {
    /// Build a registry from backends in preference order, most specific
    /// first and the terminal fallback last.
    pub fn new(backends: Vec<Arc<dyn DecodeBackend>>) -> Result<Self, RegistryError> {
        let mut seen = BTreeSet::new();
        for backend in &backends {
            if !seen.insert(backend.id()) {
                return Err(RegistryError::DuplicateBackend(backend.id()));
            }
        }
        let terminal: Vec<BackendId> = backends
            .iter()
            .filter(|backend| backend.is_terminal())
            .map(|backend| backend.id())
            .collect();
        match terminal.len() {
            0 => return Err(RegistryError::NoTerminalBackend),
            1 => {}
            _ => return Err(RegistryError::SeveralTerminalBackends(terminal)),
        }
        let last_is_terminal = backends.last().is_some_and(|backend| backend.is_terminal());
        if !last_is_terminal {
            return Err(RegistryError::TerminalBackendNotLast(terminal[0]));
        }
        Ok(Self {
            backends,
            policy: BackendPolicy::default(),
        })
    }

    /// Return this backend set under another selection policy.
    ///
    /// The backend handles are shared rather than rebuilt. This lets a
    /// conformance suite force a fresh selection for each row without naming
    /// or reconstructing the concrete backend types held by the registry.
    pub fn with_policy(&self, policy: BackendPolicy) -> Self {
        Self {
            backends: self.backends.clone(),
            policy,
        }
    }

    pub fn policy(&self) -> &BackendPolicy {
        &self.policy
    }

    /// Backend ids in preference order.
    pub fn ids(&self) -> Vec<BackendId> {
        self.backends.iter().map(|backend| backend.id()).collect()
    }

    /// The backend everything else degrades to.
    ///
    /// Total rather than fallible: [`Self::new`] refuses a registry that does
    /// not carry exactly one terminal backend, last, so there is always one to
    /// hand back.
    ///
    /// It answers a different question from [`Self::open`], which reports what
    /// *this* device happens to have. The terminal backend turns on the media
    /// alone, so what it declines no machine can play -- which is what the
    /// importer needs to know before it publishes an asset a player would then
    /// refuse.
    pub fn terminal(&self) -> &dyn DecodeBackend {
        self.backends
            .last()
            .map(Arc::as_ref)
            .expect("a registry carries a terminal backend, checked at construction")
    }

    /// Ask each allowed backend in turn and open a decoder from the first that
    /// accepts, recording what the others said.
    pub fn open(
        &self,
        request: &DecodeRequest,
        source: Arc<dyn VideoSource>,
        options: DecodeOptions,
    ) -> Result<(Box<dyn VideoDecoder>, Selection), SelectionError> {
        if let Some(forced) = self.policy.forced() {
            if !self.backends.iter().any(|backend| backend.id() == forced) {
                return Err(SelectionError::UnknownForcedBackend(forced));
            }
        }
        let mut declined = Vec::new();
        for backend in &self.backends {
            let id = backend.id();
            if !self.policy.allows(id, backend.is_terminal()) {
                declined.push(Declined {
                    backend: id,
                    reason: DeclineReason::Probe(Unsupported::Disabled),
                });
                continue;
            }
            if let Err(reason) = backend.probe(request) {
                declined.push(Declined {
                    backend: id,
                    reason: DeclineReason::Probe(reason),
                });
                continue;
            }
            match backend.open(source.clone(), options) {
                Ok(decoder) => {
                    return Ok((
                        decoder,
                        Selection {
                            chosen: id,
                            declined,
                        },
                    ));
                }
                Err(error) => declined.push(Declined {
                    backend: id,
                    reason: DeclineReason::OpenFailed(error.to_string()),
                }),
            }
        }
        Err(SelectionError::NoBackend(declined))
    }
}

/// Environment override naming the backend to use, for conformance runs and
/// for reproducing a device-specific report.
pub const VIDEO_BACKEND_ENV: &str = "ACACIA_VIDEO_BACKEND";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForcedBackendParseError {
    pub value: String,
}

impl fmt::Display for ForcedBackendParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is not a backend name; expected one of ", self.value)?;
        for (index, id) in BackendId::ALL.iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{id}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ForcedBackendParseError {}

/// Parse a backend name, taking the environment's absent value as no override.
///
/// Split from the environment read so the mapping is testable without a
/// process-wide variable, matching how the GPU adapter policy is parsed.
pub fn parse_forced_backend(
    value: Option<&OsStr>,
) -> Result<Option<BackendId>, ForcedBackendParseError> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    BackendId::ALL
        .iter()
        .copied()
        .find(|id| value.eq_ignore_ascii_case(id.as_str()))
        .map(Some)
        .ok_or_else(|| ForcedBackendParseError {
            value: value.to_string_lossy().into_owned(),
        })
}

pub fn forced_backend_from_env() -> Result<Option<BackendId>, ForcedBackendParseError> {
    parse_forced_backend(std::env::var_os(VIDEO_BACKEND_ENV).as_deref())
}

#[cfg(test)]
#[path = "../tests/registry/mod.rs"]
mod tests;
