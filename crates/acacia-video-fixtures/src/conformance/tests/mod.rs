//! Conformance suite tests.
//!
//! [`committed`] runs the suite over the media this repository ships, which is
//! the evidence itself. [`scripted`] drives the same suite with a decoder whose
//! output is written by the test, which is how a suite that only ever passes
//! is told apart from one that measures something.

mod committed;
mod scripted;

use std::sync::Arc;

use acacia_video::{
    BackendId, BackendRegistry, DecodeBackend, DecodeOptions, DecodeRequest, FramePayload,
    MemorySource, Unsupported, VideoAudioMetadata, VideoAudioTrack, VideoCodec, VideoContainer,
    VideoDecoder, VideoError, VideoFrame, VideoSource, Yuv420Planes,
};

use super::{record_rav1d_reference, ConformanceFixture};

/// What a scripted decoder does once its frames run out.
#[derive(Clone, Debug)]
enum Tail {
    /// Answers `Ok(None)` for ever, which is the contract.
    Stable,
    /// Errors instead of ever ending, which is what malformed media does.
    Error(String),
    /// Ends once, then hands back a frame it was holding.
    FrameAfterEnd(Box<VideoFrame>),
    /// Ends once, then errors.
    ErrorAfterEnd(String),
}

/// A decode backend whose output the test writes.
#[derive(Clone, Debug)]
struct Script {
    frames: Vec<VideoFrame>,
    open_error: Option<String>,
    /// What the probe answers when it answers no.
    ///
    /// Held apart from `open_error` because the two are different evidence: a
    /// probe refusal says nothing about the media, while an open failure says
    /// the backend looked at it and could not proceed.
    probe_refusal: Option<Unsupported>,
    tail: Tail,
}

impl Script {
    fn frames(frames: Vec<VideoFrame>) -> Self {
        Self {
            frames,
            open_error: None,
            probe_refusal: None,
            tail: Tail::Stable,
        }
    }

    fn refusing(open_error: &str) -> Self {
        Self {
            frames: Vec::new(),
            open_error: Some(open_error.to_owned()),
            probe_refusal: None,
            tail: Tail::Stable,
        }
    }

    /// A backend that is compiled in and finds no decoder on the machine.
    fn without_device(detail: &str) -> Self {
        Self {
            frames: Vec::new(),
            open_error: None,
            probe_refusal: Some(Unsupported::NoDeviceSupport(detail.to_owned())),
            tail: Tail::Stable,
        }
    }

    fn with_tail(mut self, tail: Tail) -> Self {
        self.tail = tail;
        self
    }
}

/// Build a one-backend registry that answers as `script` says.
///
/// The scripted backend claims [`BackendId::Av1Software`] because a registry
/// needs exactly one terminal backend, so forcing any other backend at this
/// registry is a genuine absence rather than a contrivance.
fn registry(script: Script) -> BackendRegistry {
    BackendRegistry::new(vec![terminal(script)]).expect("the scripted terminal registry is valid")
}

/// Build a registry that also carries a scripted hardware backend.
///
/// This is the shape the suite has to work in before any hardware backend
/// exists: a second backend ahead of the terminal one, judged under its own
/// declared tolerance.
fn hardware_registry(hardware: Script, software: Script) -> BackendRegistry {
    scripted_registry(BackendId::VideoToolbox, hardware, software)
}

/// A two-backend registry naming which backend sits ahead of the software one.
///
/// The identity matters to any test about the tolerance table, because a
/// backend that has recorded a tolerance and one that has not are judged by
/// different rules.
fn scripted_registry(id: BackendId, hardware: Script, software: Script) -> BackendRegistry {
    BackendRegistry::new(vec![
        Arc::new(ScriptedBackend {
            id,
            script: hardware,
        }) as Arc<dyn DecodeBackend>,
        terminal(software),
    ])
    .expect("the scripted two-backend registry is valid")
}

fn terminal(script: Script) -> Arc<dyn DecodeBackend> {
    Arc::new(ScriptedBackend {
        id: BackendId::Av1Software,
        script,
    }) as Arc<dyn DecodeBackend>
}

fn recorded_reference(frames: Vec<VideoFrame>) -> Vec<u8> {
    let registry = registry(Script::frames(frames));
    record_rav1d_reference(&registry, "recorded.webm", source(), request())
        .expect("record scripted reference through the forced registry")
}

fn fixture(name: &str, reference: Vec<u8>) -> ConformanceFixture {
    ConformanceFixture::new(name, source(), request(), reference)
}

fn rejecting_fixture(name: &str) -> ConformanceFixture {
    ConformanceFixture::rejecting(name, source(), request())
}

fn source() -> Arc<dyn VideoSource> {
    MemorySource::new(vec![0u8; 16])
}

fn request() -> DecodeRequest {
    DecodeRequest::new(VideoCodec::Av1, VideoContainer::WebM, 2, 2)
}

/// A two-by-two frame whose samples start at `value`, at presentation time `pts`.
fn frame_at(value: u8, pts: f64) -> VideoFrame {
    let planes = Yuv420Planes {
        y: vec![value, value + 1, value + 2, value + 3],
        u: vec![128],
        v: vec![129],
        y_stride: 2,
        uv_stride: 1,
    };
    let mut frame = VideoFrame::new(FramePayload::Yuv420Planar(planes), 2, 2);
    frame.pts = pts;
    frame.duration = 1.0;
    frame
}

fn frame(value: u8) -> VideoFrame {
    frame_at(value, 0.0)
}

struct ScriptedBackend {
    id: BackendId,
    script: Script,
}

impl DecodeBackend for ScriptedBackend {
    fn id(&self) -> BackendId {
        self.id
    }

    fn probe(&self, _request: &DecodeRequest) -> Result<(), Unsupported> {
        match &self.script.probe_refusal {
            Some(reason) => Err(reason.clone()),
            None => Ok(()),
        }
    }

    fn open(
        &self,
        _source: Arc<dyn VideoSource>,
        _options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError> {
        if let Some(reason) = &self.script.open_error {
            return Err(VideoError::Unsupported(reason.clone()));
        }
        Ok(Box::new(ScriptedDecoder {
            frames: self.script.frames.clone().into_iter(),
            tail: self.script.tail.clone(),
            polls_past_the_end: 0,
        }))
    }

    fn is_terminal(&self) -> bool {
        self.id == BackendId::Av1Software
    }
}

struct ScriptedDecoder {
    frames: std::vec::IntoIter<VideoFrame>,
    tail: Tail,
    polls_past_the_end: usize,
}

impl VideoDecoder for ScriptedDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        if let Some(frame) = self.frames.next() {
            return Ok(Some(frame));
        }
        self.polls_past_the_end += 1;
        match (&self.tail, self.polls_past_the_end) {
            (Tail::Stable, _) => Ok(None),
            (Tail::Error(message), _) => Err(VideoError::Decode(message.clone())),
            (Tail::FrameAfterEnd(_) | Tail::ErrorAfterEnd(_), 1) => Ok(None),
            (Tail::FrameAfterEnd(frame), _) => Ok(Some(frame.as_ref().clone())),
            (Tail::ErrorAfterEnd(message), _) => Err(VideoError::Decode(message.clone())),
        }
    }

    fn seek(&mut self, _time: f64) -> Result<(), VideoError> {
        Ok(())
    }

    fn dimensions(&self) -> (u32, u32) {
        (2, 2)
    }

    fn frame_rate(&self) -> f32 {
        1.0
    }

    fn duration(&self) -> f64 {
        1.0
    }

    fn frame_count(&self) -> Option<usize> {
        Some(self.frames.len())
    }

    fn audio(&self) -> Option<VideoAudioTrack> {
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
