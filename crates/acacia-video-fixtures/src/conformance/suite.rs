use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fmt;
use std::sync::Arc;

use acacia_video::decode::registry::{DeclineReason, Unsupported, parse_forced_backend};
use acacia_video::{
    BackendId, BackendPolicy, BackendRegistry, DecodeOptions, DecodeRequest, DisplayGeometry,
    SelectionError, VideoDecoder, VideoFrame, VideoSource,
};

use super::reference::{self, ReferenceFrame};
use super::{
    BackendTolerance, ConformanceFixture, ConformanceVerdict, Expectation, RAV1D_BACKEND_NAME,
    ReferenceRecordError,
};

/// Frames a single fixture may produce before the suite calls it unbounded.
///
/// Malformed media is the reason this exists: a decoder that loops forever on
/// a broken bitstream must fail the suite rather than hang the harness.
const MAX_FIXTURE_FRAMES: usize = 4_096;

/// Extra polls made after the first end-of-stream answer.
///
/// One `Ok(None)` says the stream ended. Repeating the question is what proves
/// the decoder stays ended rather than erroring, restarting, or yielding a
/// frame it was holding back.
const END_OF_STREAM_POLLS: usize = 3;

/// Every row one backend produced over one fixture set.
#[derive(Clone, Debug)]
pub struct BackendRun {
    /// Backend every row was forced to.
    pub backend: BackendId,
    /// One row per fixture, in catalog order.
    pub verdicts: Vec<ConformanceVerdict>,
}

impl BackendRun {
    /// The largest per-sample difference any fixture measured for this backend.
    ///
    /// This is the number a tolerance is derived from. `None` means the
    /// backend measured nothing, which for a backend that ran at all can only
    /// happen when every fixture was a refusal.
    pub fn measured_max_delta(&self) -> Option<u8> {
        self.verdicts
            .iter()
            .filter_map(ConformanceVerdict::measured_max_delta)
            .max()
    }

    /// How many fixtures supplied positive evidence.
    pub fn passed(&self) -> usize {
        self.verdicts
            .iter()
            .filter(|verdict| verdict.passed())
            .count()
    }

    /// Rows that failed, which is what a caller must report before anything else.
    pub fn failures(&self) -> impl Iterator<Item = &ConformanceVerdict> {
        self.verdicts
            .iter()
            .filter(|verdict| matches!(verdict, ConformanceVerdict::Failed { .. }))
    }

    /// Why this backend never ran, when no fixture reached it.
    ///
    /// A backend that is absent or that declined every fixture produces this
    /// instead of an empty pass. It is deliberately not an `Option<()>`: the
    /// reason is the point.
    pub fn not_run_reason(&self) -> Option<&str> {
        let first = self.verdicts.first()?.not_run_reason()?;
        self.verdicts
            .iter()
            .all(|verdict| verdict.not_run_reason().is_some())
            .then_some(first)
    }
}

impl fmt::Display for BackendRun {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let backend = self.backend;
        if let Some(reason) = self.not_run_reason() {
            return write!(
                formatter,
                "backend {backend}: not run over {} fixtures: {reason}",
                self.verdicts.len()
            );
        }
        let failures = self.failures().count();
        match self.measured_max_delta() {
            Some(delta) => write!(
                formatter,
                "backend {backend}: {} of {} fixtures passed, {failures} failed, \
                 measured maximum sample delta {delta}",
                self.passed(),
                self.verdicts.len()
            ),
            None => write!(
                formatter,
                "backend {backend}: {} of {} fixtures passed, {failures} failed, \
                 no sample delta measured",
                self.passed(),
                self.verdicts.len()
            ),
        }
    }
}

/// Judge every backend the decode contract names against `fixtures`.
///
/// Iterating [`BackendId::ALL`] rather than a hand-written list is what makes a
/// new backend inherit this suite by existing: registering it in the registry
/// turns its not-run rows into measured ones, and until a tolerance is
/// recorded for it those measured rows fail.
pub fn run_every_backend(
    registry: &BackendRegistry,
    fixtures: &[ConformanceFixture],
    tolerances: &[BackendTolerance],
) -> Vec<BackendRun> {
    let suite = ConformanceSuite::new(registry, tolerances);
    BackendId::ALL
        .iter()
        .copied()
        .map(|backend| BackendRun {
            backend,
            verdicts: fixtures
                .iter()
                .map(|fixture| suite.run(backend.as_str(), fixture))
                .collect(),
        })
        .collect()
}

/// Compares decoder output with stored rav1d evidence.
pub struct ConformanceSuite<'a> {
    registry: &'a BackendRegistry,
    tolerances: &'a [BackendTolerance],
}

impl<'a> ConformanceSuite<'a> {
    /// Use `registry` for forced selection and `tolerances` for pixel verdicts.
    pub fn new(registry: &'a BackendRegistry, tolerances: &'a [BackendTolerance]) -> Self {
        Self {
            registry,
            tolerances,
        }
    }

    /// Judge one backend against one fixture through forced registry selection.
    pub fn run(&self, backend_name: &str, fixture: &ConformanceFixture) -> ConformanceVerdict {
        let backend = match parsed_backend(backend_name) {
            Ok(backend) => backend,
            Err(reason) => return failed(fixture, None, reason),
        };
        let mut decoder = match open_forced(self.registry, backend, fixture) {
            Ok(decoder) => decoder,
            Err(OpenFailure::Absent(reason)) => {
                return ConformanceVerdict::Absent {
                    fixture: fixture.name.clone(),
                    backend,
                    reason,
                };
            }
            // Turning hostile media away before opening it is a refusal, not
            // an absence. A fixture that exists to be refused is refused as
            // often at the container guard as it is inside the decoder, and
            // both are the same evidence.
            Err(OpenFailure::Declined(reason)) if fixture.expects_refusal() => {
                return ConformanceVerdict::Rejected {
                    fixture: fixture.name.clone(),
                    backend,
                    error: reason,
                };
            }
            Err(OpenFailure::Declined(reason)) => {
                return ConformanceVerdict::Declined {
                    fixture: fixture.name.clone(),
                    backend,
                    reason,
                };
            }
        };
        match &fixture.expectation {
            Expectation::Refusal => self.judge_refusal(fixture, backend, &mut *decoder),
            Expectation::Reference(bytes) => {
                self.judge_reference(fixture, backend, &mut *decoder, bytes)
            }
        }
    }

    fn judge_refusal(
        &self,
        fixture: &ConformanceFixture,
        backend: BackendId,
        decoder: &mut dyn VideoDecoder,
    ) -> ConformanceVerdict {
        match drain(decoder) {
            Ok(frames) => failed(
                fixture,
                Some(backend),
                format!(
                    "decoded {} frames from media the reference decoder refuses",
                    frames.len()
                ),
            ),
            Err(DrainError::Decode(error)) => ConformanceVerdict::Rejected {
                fixture: fixture.name.clone(),
                backend,
                error,
            },
            Err(DrainError::Contract(reason)) => failed(fixture, Some(backend), reason),
        }
    }

    fn judge_reference(
        &self,
        fixture: &ConformanceFixture,
        backend: BackendId,
        decoder: &mut dyn VideoDecoder,
        stored: &[u8],
    ) -> ConformanceVerdict {
        let tolerance = match tolerance_for(backend, self.tolerances) {
            Ok(tolerance) => tolerance,
            Err(reason) => return failed(fixture, Some(backend), reason),
        };
        let expected = match reference::decode(stored) {
            Ok(reference) => reference,
            Err(reason) => {
                return failed(
                    fixture,
                    Some(backend),
                    format!("stored reference is invalid: {reason}"),
                );
            }
        };
        let actual = match drain(decoder) {
            Ok(frames) => frames,
            Err(DrainError::Decode(error) | DrainError::Contract(error)) => {
                return failed(fixture, Some(backend), error);
            }
        };
        if actual.len() != expected.frames.len() {
            return failed(
                fixture,
                Some(backend),
                format!(
                    "frame count differed: expected {}, decoded {}",
                    expected.frames.len(),
                    actual.len()
                ),
            );
        }
        if let Err(reason) = presentation_order(&actual) {
            return failed(fixture, Some(backend), reason);
        }
        let mut measured_max_delta = 0u8;
        for (index, (actual, expected)) in actual.iter().zip(&expected.frames).enumerate() {
            match compare_frame(actual, expected, index, tolerance) {
                Ok(delta) => measured_max_delta = measured_max_delta.max(delta),
                Err(reason) => return failed(fixture, Some(backend), reason),
            }
        }
        ConformanceVerdict::Passed {
            fixture: fixture.name.clone(),
            backend,
            frames: actual.len(),
            measured_max_delta,
            tolerance,
        }
    }
}

/// Decode a fixture through a rav1d-forced registry and compress its output.
///
/// The checked-in generator calls this in the same run that writes the media
/// and manifest, so reference bytes are never assembled by hand. It drains
/// through the same end-of-stream contract the suite enforces, so a reference
/// only exists for media rav1d finished cleanly.
pub fn record_rav1d_reference(
    registry: &BackendRegistry,
    fixture_name: &str,
    source: Arc<dyn VideoSource>,
    request: DecodeRequest,
) -> Result<Vec<u8>, ReferenceRecordError> {
    let backend = parsed_backend(RAV1D_BACKEND_NAME).map_err(ReferenceRecordError)?;
    let fixture = ConformanceFixture::new(fixture_name, source, request, Vec::<u8>::new());
    let mut decoder = open_forced(registry, backend, &fixture).map_err(|failure| {
        ReferenceRecordError(match failure {
            OpenFailure::Absent(reason) => format!("rav1d is absent: {reason}"),
            OpenFailure::Declined(reason) => format!("rav1d declined: {reason}"),
        })
    })?;
    let frames = drain(&mut *decoder)
        .map_err(|error| ReferenceRecordError(error.into_message()))
        .and_then(|frames| {
            presentation_order(&frames)
                .map(|()| frames)
                .map_err(ReferenceRecordError)
        })?;
    reference::encode(&frames).map_err(ReferenceRecordError)
}

fn parsed_backend(name: &str) -> Result<BackendId, String> {
    parse_forced_backend(Some(OsStr::new(name)))
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "a conformance row must name a backend".to_owned())
}

enum OpenFailure {
    Absent(String),
    Declined(String),
}

fn open_forced(
    registry: &BackendRegistry,
    backend: BackendId,
    fixture: &ConformanceFixture,
) -> Result<Box<dyn VideoDecoder>, OpenFailure> {
    let forced = registry.with_policy(BackendPolicy::default().force(backend));
    match forced.open(
        &fixture.request,
        Arc::clone(&fixture.source),
        DecodeOptions::default(),
    ) {
        Ok((decoder, selection)) if selection.chosen == backend => Ok(decoder),
        Ok((_, selection)) => Err(OpenFailure::Declined(format!(
            "forced selection chose {}",
            selection.chosen
        ))),
        Err(SelectionError::UnknownForcedBackend(_)) => Err(OpenFailure::Absent(format!(
            "backend {backend} is not compiled into this build"
        ))),
        Err(SelectionError::NoBackend(declined)) => {
            let Some(entry) = declined.iter().find(|entry| entry.backend == backend) else {
                return Err(OpenFailure::Declined(
                    "registry recorded no reason for the forced backend".to_owned(),
                ));
            };
            match &entry.reason {
                // A device that is not there and a backend switched off by
                // policy both answered without reading the bitstream, so
                // neither refused anything. Reported as absence rather than as
                // a decline, because the suite credits a decline on hostile
                // media as a correct refusal, and crediting a machine with no
                // decoder for refusing a broken clip puts hardware evidence in
                // the report for hardware that does not exist.
                DeclineReason::Probe(Unsupported::NoDeviceSupport(_) | Unsupported::Disabled) => {
                    Err(OpenFailure::Absent(entry.reason.to_string()))
                }
                reason => Err(OpenFailure::Declined(reason.to_string())),
            }
        }
    }
}

fn tolerance_for(backend: BackendId, tolerances: &[BackendTolerance]) -> Result<u8, String> {
    let tolerance = tolerances
        .iter()
        .find(|entry| entry.backend == backend)
        .ok_or_else(|| {
            format!(
                "backend {backend} has no measured pixel tolerance; run this suite on its \
                 hardware and record the number it measures"
            )
        })?;
    if tolerance.derivation.trim().is_empty() {
        return Err(format!(
            "backend {backend} states a tolerance of {} with no derivation beside it",
            tolerance.max_sample_delta
        ));
    }
    if backend == BackendId::Av1Software && tolerance.max_sample_delta != 0 {
        return Err(
            "rav1d records the references, so it must reproduce them with zero tolerance"
                .to_owned(),
        );
    }
    Ok(tolerance.max_sample_delta)
}

/// Why a drain stopped without a complete frame sequence.
enum DrainError {
    /// The decoder reported a decode error, which malformed media expects.
    Decode(String),
    /// The decoder broke the end-of-stream contract, which nothing expects.
    Contract(String),
}

impl DrainError {
    fn into_message(self) -> String {
        match self {
            Self::Decode(message) | Self::Contract(message) => message,
        }
    }
}

/// Pull every frame, then prove the decoder stays ended.
fn drain(decoder: &mut dyn VideoDecoder) -> Result<Vec<VideoFrame>, DrainError> {
    let mut frames = Vec::new();
    loop {
        match decoder.next_frame() {
            Ok(Some(frame)) => {
                if frames.len() == MAX_FIXTURE_FRAMES {
                    return Err(DrainError::Contract(format!(
                        "decoder produced more than {MAX_FIXTURE_FRAMES} frames without ending"
                    )));
                }
                frames.push(frame);
            }
            Ok(None) => break,
            Err(error) => {
                return Err(DrainError::Decode(format!(
                    "decode failed before end of stream: {error}"
                )));
            }
        }
    }
    end_of_stream_is_stable(decoder)?;
    Ok(frames)
}

/// A decoder that has answered `Ok(None)` must keep answering it.
///
/// Presentation polls a decoder on a clock rather than exactly once, so a
/// backend that errors, restarts, or hands back a held frame after the end of
/// the stream is a playback bug wherever that backend is selected.
fn end_of_stream_is_stable(decoder: &mut dyn VideoDecoder) -> Result<(), DrainError> {
    for poll in 1..=END_OF_STREAM_POLLS {
        match decoder.next_frame() {
            Ok(None) => {}
            Ok(Some(frame)) => {
                return Err(DrainError::Contract(format!(
                    "poll {poll} after end of stream produced another frame at {}",
                    frame.pts
                )));
            }
            Err(error) => {
                return Err(DrainError::Contract(format!(
                    "poll {poll} after end of stream failed: {error}"
                )));
            }
        }
    }
    Ok(())
}

/// Frames leave a decoder in presentation order whatever order they were coded in.
fn presentation_order(frames: &[VideoFrame]) -> Result<(), String> {
    for (index, pair) in frames.windows(2).enumerate() {
        let ordered = matches!(
            pair[0].pts.partial_cmp(&pair[1].pts),
            Some(Ordering::Less | Ordering::Equal)
        );
        if !ordered {
            return Err(format!(
                "presentation order broke: frame {index} at {} precedes frame {} at {}",
                pair[0].pts,
                index + 1,
                pair[1].pts
            ));
        }
    }
    Ok(())
}

/// Compare one frame, returning the largest per-sample difference it showed.
fn compare_frame(
    actual: &VideoFrame,
    expected: &ReferenceFrame,
    index: usize,
    tolerance: u8,
) -> Result<u8, String> {
    if actual.pts.to_bits() != expected.pts.to_bits() {
        return Err(format!(
            "frame {index} presentation timestamp differed: expected {}, decoded {}",
            expected.pts, actual.pts
        ));
    }
    if (actual.width, actual.height) != (expected.width, expected.height) {
        return Err(format!(
            "frame {index} coded dimensions differed: expected {}x{}, decoded {}x{}",
            expected.width, expected.height, actual.width, actual.height
        ));
    }
    compare_geometry(actual, expected, index)?;
    let actual_planes = reference::tight_planes(actual)?;
    let mut measured = 0u8;
    for (plane_index, plane_name) in ["Y", "U", "V"].into_iter().enumerate() {
        let actual_plane = &actual_planes[plane_index];
        let expected_plane = &expected.planes[plane_index];
        if actual_plane.len() != expected_plane.len() {
            return Err(format!(
                "frame {index} plane {plane_name} length differed: expected {}, decoded {}",
                expected_plane.len(),
                actual_plane.len()
            ));
        }
        let mut differed = 0usize;
        for (actual, expected) in actual_plane.iter().zip(expected_plane) {
            let delta = u8::abs_diff(*actual, *expected);
            measured = measured.max(delta);
            if delta > tolerance {
                differed += 1;
            }
        }
        if differed > 0 {
            let noun = if differed == 1 { "pixel" } else { "pixels" };
            return Err(format!(
                "frame {index} plane {plane_name}: {differed} {noun} differed beyond tolerance \
                 {tolerance}, the worst by {measured}"
            ));
        }
    }
    Ok(measured)
}

fn compare_geometry(
    actual: &VideoFrame,
    expected: &ReferenceFrame,
    index: usize,
) -> Result<(), String> {
    if actual.geometry.rotation != expected.geometry.rotation {
        return Err(format!(
            "frame {index} rotation differed: expected {:?}, decoded {:?}",
            expected.geometry.rotation, actual.geometry.rotation
        ));
    }
    if actual.geometry.pixel_aspect_ratio.to_bits()
        != expected.geometry.pixel_aspect_ratio.to_bits()
    {
        return Err(format!(
            "frame {index} pixel aspect ratio differed: expected {}, decoded {}",
            expected.geometry.pixel_aspect_ratio, actual.geometry.pixel_aspect_ratio
        ));
    }
    if geometry_without_rotation_and_aspect(actual.geometry)
        != geometry_without_rotation_and_aspect(expected.geometry)
    {
        return Err(format!(
            "frame {index} display geometry differed: expected {:?}, decoded {:?}",
            expected.geometry, actual.geometry
        ));
    }
    let coded = [actual.width as f32, actual.height as f32];
    let actual_display = actual.geometry.display_size(coded);
    let expected_display = expected.geometry.display_size(coded);
    if actual_display.map(f32::to_bits) != expected_display.map(f32::to_bits) {
        return Err(format!(
            "frame {index} display size differed: expected {expected_display:?}, decoded {actual_display:?}"
        ));
    }
    Ok(())
}

fn geometry_without_rotation_and_aspect(geometry: DisplayGeometry) -> (bool, [u32; 4]) {
    (
        geometry.mirrored,
        [
            geometry.crop.x.to_bits(),
            geometry.crop.y.to_bits(),
            geometry.crop.width.to_bits(),
            geometry.crop.height.to_bits(),
        ],
    )
}

fn failed(
    fixture: &ConformanceFixture,
    backend: Option<BackendId>,
    reason: String,
) -> ConformanceVerdict {
    ConformanceVerdict::Failed {
        fixture: fixture.name.clone(),
        backend,
        reason,
    }
}
