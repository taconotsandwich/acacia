//! Backend-neutral video decode conformance.
//!
//! Every backend is judged by the same measurements over the same committed
//! media: how many frames it produced, in what presentation order, how far its
//! samples sit from the stored rav1d reference, and what it does once the
//! stream ends. A row always enters through [`BackendRegistry`] and forces the
//! backend under test, so the concrete backend type is never part of this API
//! and a backend added to the registry inherits the suite by existing.
//!
//! The stored references are rav1d's own output. rav1d is the backend that has
//! to run everywhere and the one every other backend degrades to, which is
//! what makes it the reference -- not a claim that it is an absolute codec
//! oracle. A hardware backend is therefore allowed to differ from it by a
//! stated per-backend amount, and that amount is measured by
//! [`BackendRun::measured_max_delta`] rather than assumed.

mod catalog;
mod reference;
mod suite;

use std::fmt;
use std::sync::Arc;

use acacia_video::{BackendId, DecodeRequest, VideoSource};

pub use catalog::committed_fixtures;
pub use suite::{BackendRun, ConformanceSuite, record_rav1d_reference, run_every_backend};

/// The canonical registry name of the backend that defines stored references.
pub const RAV1D_BACKEND_NAME: &str = "av1-software";

/// The byte encoding named in each reference-bearing manifest entry.
pub const REFERENCE_COMPRESSION: &str = "predictive-rle-v1";

/// One measured maximum per-sample delta for one backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendTolerance {
    /// Backend whose decoded samples were measured.
    pub backend: BackendId,
    /// Largest absolute difference accepted for one eight-bit sample.
    pub max_sample_delta: u8,
    /// How the number was obtained, kept beside the number it justifies.
    pub derivation: &'static str,
}

/// Tolerances supported by the checked-in evidence.
///
/// An entry is added only after that backend has run this suite on its own
/// hardware and [`BackendRun::measured_max_delta`] reported a number. No value
/// is reserved or guessed for a backend that has produced no evidence: a
/// backend registered without an entry here fails the suite rather than
/// passing it under a borrowed number.
pub const BACKEND_TOLERANCES: &[BackendTolerance] = &[
    BackendTolerance {
        backend: BackendId::Av1Software,
        max_sample_delta: 0,
        derivation: "measured on every committed fixture: rav1d reproduces the \
                     references it recorded with no sample differing at all",
    },
    BackendTolerance {
        backend: BackendId::Vulkan,
        max_sample_delta: 0,
        derivation: "measured on an NVIDIA RTX 3090, driver 580.65.06, Vulkan \
                     1.4.312, by the hardware comparison in \
                     acacia-video-vulkan: every decoded frame of the 256x256 \
                     fixture and the frame after a seek matched the rav1d \
                     reference with no sample differing at all. Recorded from \
                     that harness rather than from this suite because the \
                     device was reachable then and is not now; the suite \
                     re-derives it on any host that can decode",
    },
    BackendTolerance {
        backend: BackendId::VideoToolbox,
        max_sample_delta: 0,
        derivation: "measured on every committed fixture by the suite in \
                     acacia-video-videotoolbox, on Apple silicon: the hardware \
                     decoder reproduces the rav1d references with no sample \
                     differing at all",
    },
];

/// What a fixture's media is expected to do in a conforming decoder.
#[derive(Clone, Debug)]
enum Expectation {
    /// Decoded planes must agree with these stored rav1d reference bytes.
    Reference(Arc<[u8]>),
    /// rav1d cannot decode this media, so no backend may silently succeed on
    /// it. Refusal is as much a conformance property as agreement is: a
    /// backend that returns pictures where the reference decoder reports an
    /// error is producing pixels nothing else in the engine can reproduce.
    Refusal,
}

/// One encoded fixture and what a conforming decoder must do with it.
#[derive(Clone, Debug)]
pub struct ConformanceFixture {
    name: String,
    source: Arc<dyn VideoSource>,
    request: DecodeRequest,
    expectation: Expectation,
}

impl ConformanceFixture {
    /// Pair media with the request used to probe it and its stored reference.
    pub fn new(
        name: impl Into<String>,
        source: Arc<dyn VideoSource>,
        request: DecodeRequest,
        reference: impl Into<Arc<[u8]>>,
    ) -> Self {
        Self {
            name: name.into(),
            source,
            request,
            expectation: Expectation::Reference(reference.into()),
        }
    }

    /// Pair media the reference decoder refuses with the request that probes it.
    pub fn rejecting(
        name: impl Into<String>,
        source: Arc<dyn VideoSource>,
        request: DecodeRequest,
    ) -> Self {
        Self {
            name: name.into(),
            source,
            request,
            expectation: Expectation::Refusal,
        }
    }

    /// Property-oriented fixture filename used in verdicts.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether a conforming backend must report an error for this media.
    /// The media itself, for a caller judging something other than conformance.
    ///
    /// The suite decodes fixtures through a forced registry, which answers what
    /// a backend produces. A caller asking a different question -- which
    /// backend the shipping registry picks, say -- needs the same media
    /// without that forcing.
    pub fn source(&self) -> Arc<dyn VideoSource> {
        Arc::clone(&self.source)
    }

    /// What this fixture asks a registry to decode.
    pub fn request(&self) -> &DecodeRequest {
        &self.request
    }

    pub fn expects_refusal(&self) -> bool {
        matches!(self.expectation, Expectation::Refusal)
    }
}

/// Outcome of judging one backend against one fixture.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConformanceVerdict {
    /// Every required observation matched within the backend's tolerance.
    Passed {
        /// Fixture that was decoded.
        fixture: String,
        /// Backend selected by the forced registry policy.
        backend: BackendId,
        /// Number of frames compared in presentation order.
        frames: usize,
        /// Largest absolute per-sample difference actually observed.
        measured_max_delta: u8,
        /// Maximum per-sample difference this backend was allowed.
        tolerance: u8,
    },
    /// The backend refused media the reference decoder also refuses.
    Rejected {
        /// Fixture the backend was right to refuse.
        fixture: String,
        /// Backend selected by the forced registry policy.
        backend: BackendId,
        /// The error the backend reported, kept so two backends can be
        /// compared on what they said and not only on that they failed.
        error: String,
    },
    /// The backend was present but refused to open this fixture.
    Declined {
        /// Fixture the backend refused.
        fixture: String,
        /// Backend selected by the forced registry policy.
        backend: BackendId,
        /// Probe or open reason retained by the registry.
        reason: String,
    },
    /// The requested backend is not compiled into this registry.
    Absent {
        /// Fixture that would have been decoded.
        fixture: String,
        /// Backend missing from the registry.
        backend: BackendId,
        /// Named absence suitable for a harness report.
        reason: String,
    },
    /// The backend opened but did not conform, or the evidence was invalid.
    Failed {
        /// Fixture whose evidence failed.
        fixture: String,
        /// Parsed backend when the name was valid.
        backend: Option<BackendId>,
        /// Specific count, order, timestamp, geometry, plane, end-of-stream,
        /// or evidence failure.
        reason: String,
    },
}

impl ConformanceVerdict {
    /// Whether this fixture supplied positive conformance evidence.
    ///
    /// A correct refusal counts: the fixture was run and the backend behaved.
    pub fn passed(&self) -> bool {
        matches!(self, Self::Passed { .. } | Self::Rejected { .. })
    }

    /// Whether the backend never ran, and the reason it did not.
    ///
    /// This is what keeps an unavailable backend from reading as a pass. A row
    /// is either measured, failed, or explicitly not run with a reason.
    pub fn not_run_reason(&self) -> Option<&str> {
        match self {
            Self::Absent { reason, .. } | Self::Declined { reason, .. } => Some(reason),
            Self::Passed { .. } | Self::Rejected { .. } | Self::Failed { .. } => None,
        }
    }

    /// The largest per-sample difference this row observed, when it measured one.
    pub fn measured_max_delta(&self) -> Option<u8> {
        match self {
            Self::Passed {
                measured_max_delta, ..
            } => Some(*measured_max_delta),
            _ => None,
        }
    }

    /// The fixture this row judged.
    pub fn fixture(&self) -> &str {
        match self {
            Self::Passed { fixture, .. }
            | Self::Rejected { fixture, .. }
            | Self::Declined { fixture, .. }
            | Self::Absent { fixture, .. }
            | Self::Failed { fixture, .. } => fixture,
        }
    }
}

impl fmt::Display for ConformanceVerdict {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Passed {
                fixture,
                backend,
                frames,
                measured_max_delta,
                tolerance,
            } => write!(
                formatter,
                "fixture {fixture}, backend {backend}: passed {frames} frames, \
                 measured maximum sample delta {measured_max_delta} within tolerance {tolerance}"
            ),
            Self::Rejected {
                fixture,
                backend,
                error,
            } => write!(
                formatter,
                "fixture {fixture}, backend {backend}: refused as the reference decoder does: {error}"
            ),
            Self::Declined {
                fixture,
                backend,
                reason,
            } => write!(
                formatter,
                "fixture {fixture}, backend {backend}: declined: {reason}"
            ),
            Self::Absent {
                fixture,
                backend,
                reason,
            } => write!(
                formatter,
                "fixture {fixture}, backend {backend}: absent: {reason}"
            ),
            Self::Failed {
                fixture,
                backend,
                reason,
            } => match backend {
                Some(backend) => {
                    write!(
                        formatter,
                        "fixture {fixture}, backend {backend}: failed: {reason}"
                    )
                }
                None => write!(formatter, "fixture {fixture}: failed: {reason}"),
            },
        }
    }
}

/// Error produced while recording a new rav1d reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceRecordError(String);

impl fmt::Display for ReferenceRecordError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ReferenceRecordError {}

#[cfg(test)]
#[path = "../tests/conformance/mod.rs"]
mod tests;
