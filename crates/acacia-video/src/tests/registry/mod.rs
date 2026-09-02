//! Selection rules, exercised against backends that decode nothing.
//!
//! The registry's job is deciding, not decoding, so the backends here are
//! scripted: each one accepts or declines on command and reports whether it
//! was opened. That is what makes "the terminal fallback is never skipped"
//! and "a forced backend does not fall back" testable without hardware.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::decode::{VideoAudioMetadata, VideoFrame};
use crate::source::MemorySource;

/// A backend that answers as instructed and counts its opens.
struct ScriptedBackend {
    id: BackendId,
    terminal: bool,
    probe: Option<Unsupported>,
    open_fails: bool,
    opens: AtomicUsize,
}

impl ScriptedBackend {
    fn accepting(id: BackendId) -> Self {
        Self {
            id,
            terminal: false,
            probe: None,
            open_fails: false,
            opens: AtomicUsize::new(0),
        }
    }

    fn declining(id: BackendId, reason: Unsupported) -> Self {
        Self {
            probe: Some(reason),
            ..Self::accepting(id)
        }
    }

    /// Accepts at probe and fails at open -- what a backend whose real answer
    /// is only known by opening looks like when the answer is no.
    fn failing_to_open(id: BackendId) -> Self {
        Self {
            open_fails: true,
            ..Self::accepting(id)
        }
    }

    fn terminal(mut self) -> Self {
        self.terminal = true;
        self
    }

    fn opens(&self) -> usize {
        self.opens.load(Ordering::Relaxed)
    }
}

impl DecodeBackend for ScriptedBackend {
    fn id(&self) -> BackendId {
        self.id
    }

    fn probe(&self, _request: &DecodeRequest) -> Result<(), Unsupported> {
        match &self.probe {
            Some(reason) => Err(reason.clone()),
            None => Ok(()),
        }
    }

    fn open(
        &self,
        _source: Arc<dyn VideoSource>,
        _options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError> {
        self.opens.fetch_add(1, Ordering::Relaxed);
        if self.open_fails {
            return Err(VideoError::Decode("scripted open failure".into()));
        }
        Ok(Box::new(NoDecoder))
    }

    fn is_terminal(&self) -> bool {
        self.terminal
    }
}

/// A decoder that never produces a frame. Selection is what is under test.
struct NoDecoder;

impl VideoDecoder for NoDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        Ok(None)
    }
    fn seek(&mut self, _time: f64) -> Result<(), VideoError> {
        Ok(())
    }
    fn dimensions(&self) -> (u32, u32) {
        (0, 0)
    }
    fn frame_rate(&self) -> f32 {
        1.0
    }
    fn duration(&self) -> f64 {
        0.0
    }
    fn frame_count(&self) -> Option<usize> {
        None
    }
    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        None
    }
    fn codec(&self) -> VideoCodec {
        VideoCodec::Av1
    }
    fn container(&self) -> VideoContainer {
        VideoContainer::WebM
    }
}

fn request() -> DecodeRequest {
    DecodeRequest::new(VideoCodec::Av1, VideoContainer::WebM, 64, 64)
}

fn source() -> Arc<dyn VideoSource> {
    MemorySource::new(vec![0u8; 16])
}

fn registry(backends: Vec<Arc<ScriptedBackend>>) -> Result<BackendRegistry, RegistryError> {
    BackendRegistry::new(
        backends
            .into_iter()
            .map(|backend| backend as Arc<dyn DecodeBackend>)
            .collect(),
    )
}

#[test]
fn the_first_backend_that_accepts_serves_the_clip() {
    let hardware = Arc::new(ScriptedBackend::accepting(BackendId::Vulkan));
    let software = Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal());
    let registry = registry(vec![hardware.clone(), software.clone()])
        .expect("registry builds")
        .with_policy(BackendPolicy::default().enable(BackendId::Vulkan));

    let (_, selection) = registry
        .open(&request(), source(), DecodeOptions::default())
        .expect("a backend accepts");

    assert_eq!(selection.chosen, BackendId::Vulkan);
    assert!(selection.declined.is_empty());
    assert_eq!(software.opens(), 0, "the fallback must not be opened too");
    assert_eq!(hardware.opens(), 1);
}

#[test]
fn a_backend_that_declines_is_recorded_with_its_reason() {
    let hardware = Arc::new(ScriptedBackend::declining(
        BackendId::Vulkan,
        Unsupported::NoDeviceSupport("no AV1 decode queue".into()),
    ));
    let software = Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal());
    let registry = registry(vec![hardware.clone(), software])
        .expect("registry builds")
        .with_policy(BackendPolicy::default().enable(BackendId::Vulkan));

    let (_, selection) = registry
        .open(&request(), source(), DecodeOptions::default())
        .expect("the fallback accepts");

    assert_eq!(selection.chosen, BackendId::Av1Software);
    assert_eq!(
        selection.declined,
        vec![Declined {
            backend: BackendId::Vulkan,
            reason: DeclineReason::Probe(Unsupported::NoDeviceSupport(
                "no AV1 decode queue".into()
            )),
        }]
    );
    assert_eq!(
        hardware.opens(),
        0,
        "a probe decline must not open anything"
    );
    // The reason has to survive as text too: this is what a report shows.
    assert!(
        selection.to_string().contains("no AV1 decode queue"),
        "{selection}"
    );
}

#[test]
fn a_backend_that_accepts_then_fails_to_open_falls_through() {
    // The case the terminal fallback exists for. It is recorded differently
    // from a probe decline on purpose: this one is a bug, not a device limit.
    let hardware = Arc::new(ScriptedBackend::failing_to_open(BackendId::Vulkan));
    let software = Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal());
    let registry = registry(vec![hardware.clone(), software.clone()])
        .expect("registry builds")
        .with_policy(BackendPolicy::default().enable(BackendId::Vulkan));

    let (_, selection) = registry
        .open(&request(), source(), DecodeOptions::default())
        .expect("the fallback accepts");

    assert_eq!(selection.chosen, BackendId::Av1Software);
    assert_eq!(hardware.opens(), 1, "it was tried");
    assert_eq!(software.opens(), 1);
    assert!(matches!(
        selection.declined.as_slice(),
        [Declined {
            backend: BackendId::Vulkan,
            reason: DeclineReason::OpenFailed(_),
        }]
    ));
}

#[test]
fn an_unproven_backend_is_off_until_it_is_switched_on() {
    // Shipping unvalidated code is fine; shipping it on the path every player
    // takes is not.
    let hardware = Arc::new(ScriptedBackend::accepting(BackendId::VideoToolbox));
    let software = Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal());
    let registry = registry(vec![hardware.clone(), software]).expect("registry builds");

    let (_, selection) = registry
        .open(&request(), source(), DecodeOptions::default())
        .expect("the fallback accepts");

    assert_eq!(selection.chosen, BackendId::Av1Software);
    assert_eq!(hardware.opens(), 0);
    assert_eq!(
        selection.declined,
        vec![Declined {
            backend: BackendId::VideoToolbox,
            reason: DeclineReason::Probe(Unsupported::Disabled),
        }],
        "being switched off is still an answer the report has to carry"
    );
}

#[test]
fn the_terminal_backend_is_reached_even_when_every_other_declines() {
    let vulkan = Arc::new(ScriptedBackend::declining(
        BackendId::Vulkan,
        Unsupported::Codec(VideoCodec::Av1),
    ));
    let videotoolbox = Arc::new(ScriptedBackend::failing_to_open(BackendId::VideoToolbox));
    let software = Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal());
    let registry = registry(vec![vulkan, videotoolbox, software])
        .expect("registry builds")
        .with_policy(
            BackendPolicy::default()
                .enable(BackendId::Vulkan)
                .enable(BackendId::VideoToolbox),
        );

    let (_, selection) = registry
        .open(&request(), source(), DecodeOptions::default())
        .expect("the fallback accepts");

    assert_eq!(selection.chosen, BackendId::Av1Software);
    assert_eq!(selection.declined.len(), 2);
}

#[test]
fn forcing_a_backend_removes_the_fallback_rather_than_hiding_the_failure() {
    // A conformance run that quietly completed on the software decoder would
    // report the hardware backend as passing.
    let hardware = Arc::new(ScriptedBackend::failing_to_open(BackendId::Vulkan));
    let software = Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal());
    let registry = registry(vec![hardware, software.clone()])
        .expect("registry builds")
        .with_policy(BackendPolicy::default().force(BackendId::Vulkan));

    // `expect_err` would need the decoder to be `Debug`, which a decoder has
    // no reason to be.
    let Err(error) = registry.open(&request(), source(), DecodeOptions::default()) else {
        panic!("a forced backend that fails must fail");
    };

    assert_eq!(software.opens(), 0, "the fallback must not rescue a force");
    let SelectionError::NoBackend(declined) = error else {
        panic!("expected every backend to have declined, got {error}");
    };
    assert!(matches!(
        declined.as_slice(),
        [
            Declined {
                backend: BackendId::Vulkan,
                reason: DeclineReason::OpenFailed(_),
            },
            Declined {
                backend: BackendId::Av1Software,
                reason: DeclineReason::Probe(Unsupported::Disabled),
            },
        ]
    ));
}

#[test]
fn forcing_a_backend_this_build_does_not_carry_is_an_error() {
    let software = Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal());
    let registry = registry(vec![software])
        .expect("registry builds")
        .with_policy(BackendPolicy::default().force(BackendId::WebCodecs));

    assert_eq!(
        registry
            .open(&request(), source(), DecodeOptions::default())
            .err(),
        Some(SelectionError::UnknownForcedBackend(BackendId::WebCodecs))
    );
}

#[test]
fn a_registry_without_a_terminal_backend_is_refused() {
    let error = registry(vec![Arc::new(ScriptedBackend::accepting(
        BackendId::Vulkan,
    ))])
    .expect_err("nothing to degrade to");
    assert_eq!(error, RegistryError::NoTerminalBackend);
}

#[test]
fn a_terminal_backend_that_is_not_last_is_refused() {
    // It accepts everything the backends after it would have been asked
    // about, so it would shadow them silently.
    let error = registry(vec![
        Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal()),
        Arc::new(ScriptedBackend::accepting(BackendId::Vulkan)),
    ])
    .expect_err("preference order must end at the fallback");
    assert_eq!(
        error,
        RegistryError::TerminalBackendNotLast(BackendId::Av1Software)
    );
}

#[test]
fn two_terminal_backends_or_two_of_one_backend_are_refused() {
    let error = registry(vec![
        Arc::new(ScriptedBackend::accepting(BackendId::Vulkan).terminal()),
        Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal()),
    ])
    .expect_err("exactly one backend degrades to nothing");
    assert_eq!(
        error,
        RegistryError::SeveralTerminalBackends(vec![BackendId::Vulkan, BackendId::Av1Software])
    );

    let error = registry(vec![
        Arc::new(ScriptedBackend::accepting(BackendId::Vulkan)),
        Arc::new(ScriptedBackend::accepting(BackendId::Vulkan)),
        Arc::new(ScriptedBackend::accepting(BackendId::Av1Software).terminal()),
    ])
    .expect_err("a backend cannot be registered twice");
    assert_eq!(error, RegistryError::DuplicateBackend(BackendId::Vulkan));
}

#[test]
fn the_backend_override_is_parsed_without_touching_the_environment() {
    use std::ffi::OsStr;

    assert_eq!(parse_forced_backend(None), Ok(None));
    assert_eq!(parse_forced_backend(Some(OsStr::new(""))), Ok(None));
    for id in BackendId::ALL {
        assert_eq!(
            parse_forced_backend(Some(OsStr::new(id.as_str()))),
            Ok(Some(*id)),
            "{id}"
        );
    }
    assert_eq!(
        parse_forced_backend(Some(OsStr::new("VideoToolbox"))),
        Ok(Some(BackendId::VideoToolbox))
    );

    let error = parse_forced_backend(Some(OsStr::new("dav1d")))
        .expect_err("an unknown name must not be ignored");
    assert_eq!(error.value, "dav1d");
    // A typo has to name the alternatives, or the override is unusable.
    assert!(error.to_string().contains("av1-software"), "{error}");
}

#[test]
fn v1_backend_capability_identifiers_are_exact() {
    assert_eq!(VIDEO_BACKEND_CAPABILITY_IDENTIFIERS_V1, 1);
    for (id, name, code) in [
        (BackendId::Av1Software, "av1-software", 1),
        (BackendId::Vulkan, "vulkan", 2),
        (BackendId::VideoToolbox, "videotoolbox", 3),
        (BackendId::WebCodecs, "webcodecs", 4),
    ] {
        assert_eq!(id.as_str(), name, "{id:?} changed its v1 string");
        assert_eq!(id.code(), code, "{id:?} changed its v1 ABI value");
    }
}
