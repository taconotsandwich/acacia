//! Microphone capture on the web. `getUserMedia` feeds a
//! `MediaStreamAudioSourceNode` into an `AudioWorkletNode` on a context of
//! this module's own; the processor posts each block to the main thread,
//! where it enters the same ring native capture fills.
//!
//! The browser mixes the track to the channel count asked for and runs the
//! context at the requested rate when it accepts one, so the ring usually
//! holds the delivered format and nothing is converted. Processing controls
//! request raw capture by default and report the track's actual settings.
//! The stream opens after `open` returns:
//! until then the format carries the requested device id and no name, and a
//! refused or missing microphone reports as a lost device.

use acacia_audio_mixer::input::AudioInputOptionsInternal;
use acacia_audio_mixer::input::processing::AudioInputProcessingVerificationInternal;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;

use acacia_audio_core::AudioError;
use acacia_audio_mixer::clock::DspClock;

use super::{DeviceFormat, Opened};
use acacia_audio_mixer::input::ring::{CaptureShared, CaptureWriter, capture_ring};
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
use acacia_audio_mixer::{input::timestamp::AudioTimestampSource, input::types::AudioInputOptions};

#[cfg(feature = "test-support")]
pub mod lifecycle;

#[cfg(not(feature = "test-support"))]
mod lifecycle;

#[cfg(feature = "test-support")]
pub mod processing;

#[cfg(not(feature = "test-support"))]
pub(crate) mod processing;

#[cfg(feature = "test-support")]
pub mod storage;

#[cfg(not(feature = "test-support"))]
mod storage;

/// Frames per posted block when `buffer_size` leaves the choice here: four
/// render quanta, about ten milliseconds at 48 kHz.
const DEFAULT_CHUNK_FRAMES: u32 = 512;

/// The processor gathers `chunkFrames` interleaved frames and posts them,
/// reusing the buffers the main thread sends back.
const PROCESSOR_JS: &str = include_str!("web/processor.js");

thread_local! {
    static CAPTURES: RefCell<HashMap<u64, WebCapture>> = RefCell::new(HashMap::new());
}
static NEXT_CAPTURE: AtomicU64 = AtomicU64::new(1);

/// Keeps the capture's browser objects alive. Dropping it stops the track
/// and closes the context.
pub(super) struct Owner {
    id: u64,
}

/// What the track reports once the stream has opened.
pub(super) struct TrackIdentity {
    pub device_id: String,
    pub label: String,
}

/// A window listener that resumes the context on the gesture it needs.
type ResumeListener = (&'static str, Closure<dyn FnMut(web_sys::Event)>);

/// The main-thread side of one capture, in the thread local map because
/// closures and JS handles cannot leave the thread.
struct WebCapture {
    context: web_sys::AudioContext,
    window: web_sys::Window,
    resume: Vec<ResumeListener>,
    connected: Option<Connected>,
    identity: Option<TrackIdentity>,
    storage: Option<Rc<acacia_audio_core::memory::MemoryReservation>>,
}

/// The graph once the stream and the processor are both in.
struct Connected {
    stream: web_sys::MediaStream,
    source: web_sys::MediaStreamAudioSourceNode,
    node: web_sys::AudioWorkletNode,
    port: web_sys::MessagePort,
    _on_block: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _on_error: Closure<dyn FnMut(web_sys::Event)>,
    lifecycle: lifecycle::Lifecycle,
}

struct StreamRequest {
    device: Option<String>,
    channels: u16,
    source_channel: Option<u16>,
    chunk_frames: u32,
    buffer_count: u32,
    processing: acacia_audio_mixer::input::processing::AudioInputProcessingOptions,
}

/// Build the ring and the context now and let the stream arrive.
pub(super) fn open(
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    sample_rate: u32,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Opened, AudioError> {
    if let Some(device) = &options.device {
        acacia_audio_mixer::backend::browser_device(device)?;
    }
    let window = web_sys::window().ok_or_else(|| {
        AudioError::Device("microphone capture needs the browser main thread".to_string())
    })?;
    let media = window
        .navigator()
        .media_devices()
        .map_err(|error| AudioError::Device(format!("mediaDevices: {}", describe(&error))))?;
    let context = new_context(sample_rate)?;
    let mut capture = WebCapture {
        context: context.clone(),
        window: window.clone(),
        resume: Vec::new(),
        connected: None,
        identity: None,
        storage: None,
    };
    let device_rate = context.sample_rate().round() as u32;
    let device_channels = if let Some(channel) = options.source_channel {
        channel + 1
    } else if options.channels == 0 {
        1
    } else {
        options.channels
    };
    let channels = options.capture_channels(device_channels)?;
    let capacity_frames = options.capacity_frames(device_rate)?;
    let chunk_frames = if options.buffer_size == 0 {
        DEFAULT_CHUNK_FRAMES
    } else {
        options.buffer_size
    }
    .clamp(1, u32::try_from(capacity_frames).unwrap_or(u32::MAX));
    let buffer_count = u32::try_from(capacity_frames.div_ceil(chunk_frames as usize).max(2))
        .map_err(|_| AudioError::InvalidParameter {
            name: "capture transfer buffers",
            reason: "buffer count exceeds the browser range",
        })?;
    let storage = storage::reserve(memory, chunk_frames, channels, buffer_count)?;
    capture.storage = Some(Rc::clone(&storage));
    let (writer, reader) = capture_ring(
        capacity_frames,
        usize::from(channels),
        device_rate,
        clock,
        memory,
    )?;

    for event in ["pointerdown", "keydown"] {
        let context = context.clone();
        // Resume is asynchronous; captured frames confirm the context runs.
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            let _ = context.resume();
        });
        window
            .add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
            .map_err(|error| {
                AudioError::Device(format!("capture activation: {}", describe(&error)))
            })?;
        capture.resume.push((event, listener));
    }
    let id = NEXT_CAPTURE.fetch_add(1, Ordering::Relaxed);
    CAPTURES.with(|captures| captures.borrow_mut().insert(id, capture));
    let request = StreamRequest {
        device: options.device.clone(),
        channels,
        source_channel: options.source_channel,
        chunk_frames,
        buffer_count,
        processing: options.processing,
    };
    wasm_bindgen_futures::spawn_local(connect(id, media, request, writer, storage));
    Ok(Opened {
        owner: Owner { id },
        reader,
        device: DeviceFormat {
            buffering: Default::default(),
            id: options
                .device
                .clone()
                .unwrap_or_else(|| "webaudio:default".to_string()),
            name: String::new(),
            channels: device_channels,
            sample_rate: device_rate,
        },
    })
}

impl Owner {
    pub(super) fn processing_status(
        &self,
    ) -> acacia_audio_mixer::input::processing::AudioInputProcessingStatus {
        CAPTURES.with(|captures| {
            captures
                .borrow()
                .get(&self.id)
                .and_then(|capture| capture.connected.as_ref())
                .map_or_else(
                    acacia_audio_mixer::input::processing::AudioInputProcessingStatus::default,
                    |connected| processing::status(&connected.stream),
                )
        })
    }

    /// What the track reported, once, after the stream opened.
    pub(super) fn take_identity(&self) -> Option<TrackIdentity> {
        CAPTURES.with(|captures| {
            captures
                .borrow_mut()
                .get_mut(&self.id)
                .and_then(|capture| capture.identity.take())
        })
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let capture = CAPTURES.with(|captures| captures.borrow_mut().remove(&self.id));
        drop(capture);
    }
}

impl Drop for WebCapture {
    fn drop(&mut self) {
        for (event, listener) in &self.resume {
            let _ = self
                .window
                .remove_event_listener_with_callback(event, listener.as_ref().unchecked_ref());
        }
        if let Some(connected) = self.connected.take() {
            connected.close();
        }
        let storage = self.storage.take();
        if self.context.state() != web_sys::AudioContextState::Closed
            && let Ok(closed) = self.context.close()
        {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = JsFuture::from(closed).await;
                drop(storage);
            });
        }
    }
}

impl Connected {
    fn close(self) {
        drop(self.lifecycle);
        let _ = self.port.post_message(&JsValue::from_str("stop"));
        self.port.set_onmessage(None);
        self.port.close();
        self.node.set_onprocessorerror(None);
        let _ = self.node.disconnect();
        let _ = self.source.disconnect();
        stop_tracks(&self.stream);
    }
}

/// A context at `sample_rate`, or at the browser's own rate when it refuses
/// that one; the converter then bridges the two.
fn new_context(sample_rate: u32) -> Result<web_sys::AudioContext, AudioError> {
    let options = web_sys::AudioContextOptions::new();
    options.set_sample_rate(sample_rate as f32);
    web_sys::AudioContext::new_with_context_options(&options)
        .or_else(|_| web_sys::AudioContext::new())
        .map_err(|error| AudioError::Device(format!("AudioContext: {}", describe(&error))))
}

pub(super) fn describe(error: &JsValue) -> String {
    match error.dyn_ref::<web_sys::DomException>() {
        Some(exception) => format!("{}: {}", exception.name(), exception.message()),
        None => error.as_string().unwrap_or_else(|| format!("{error:?}")),
    }
}

fn context_of(id: u64) -> Option<web_sys::AudioContext> {
    CAPTURES.with(|captures| {
        captures
            .borrow()
            .get(&id)
            .map(|capture| capture.context.clone())
    })
}

fn tracks(stream: &web_sys::MediaStream) -> Vec<web_sys::MediaStreamTrack> {
    stream
        .get_audio_tracks()
        .iter()
        .filter_map(|track| track.dyn_into::<web_sys::MediaStreamTrack>().ok())
        .collect()
}

pub(super) fn stop_tracks(stream: &web_sys::MediaStream) {
    for track in tracks(stream) {
        track.set_onended(None);
        track.stop();
    }
}

async fn connect(
    id: u64,
    media: web_sys::MediaDevices,
    request: StreamRequest,
    writer: CaptureWriter,
    _storage: Rc<acacia_audio_core::memory::MemoryReservation>,
) {
    let shared = writer.shared();
    if let Err(message) = connect_capture(id, &media, &request, writer).await {
        shared.report_lost(message);
    }
}

/// The stream, then the processor, then the graph. A capture stopped while
/// either was pending lets go of what arrived.
async fn connect_capture(
    id: u64,
    media: &web_sys::MediaDevices,
    request: &StreamRequest,
    writer: CaptureWriter,
) -> Result<(), String> {
    let stream = open_stream(media, request).await?;
    if let Err(error) = request.processing.verify(processing::status(&stream)) {
        stop_tracks(&stream);
        return Err(error.to_string());
    }
    let Some(context) = context_of(id) else {
        stop_tracks(&stream);
        return Ok(());
    };
    if let Err(message) = register_processor(&context).await {
        stop_tracks(&stream);
        return Err(message);
    }
    if context_of(id).is_none() {
        stop_tracks(&stream);
        return Ok(());
    }
    let (connected, identity) = match build_graph(&context, &stream, request, writer) {
        Ok(built) => built,
        Err(message) => {
            stop_tracks(&stream);
            return Err(message);
        }
    };
    let _ = context.resume();
    CAPTURES.with(|captures| {
        if let Some(capture) = captures.borrow_mut().get_mut(&id) {
            capture.connected = Some(connected);
            capture.identity = identity;
        }
    });
    Ok(())
}

async fn open_stream(
    media: &web_sys::MediaDevices,
    request: &StreamRequest,
) -> Result<web_sys::MediaStream, String> {
    let audio = web_sys::MediaTrackConstraints::new();
    processing::apply(&audio, request.processing);
    if let Some(channel) = request.source_channel {
        let count = js_sys::Object::new();
        js_sys::Reflect::set(&count, &"min".into(), &u32::from(channel + 1).into())
            .map_err(|error| describe(&error))?;
        js_sys::Reflect::set(&audio, &"channelCount".into(), &count)
            .map_err(|error| describe(&error))?;
    } else {
        audio.set_channel_count_i32(i32::from(request.channels));
    }
    if let Some(device) = &request.device {
        let exact = web_sys::ConstrainDomStringParameters::new();
        exact.set_exact_str(
            acacia_audio_mixer::backend::browser_device(device)
                .map_err(|error| error.to_string())?,
        );
        audio.set_device_id_constrain_dom_string_parameters(&exact);
    }
    let constraints = web_sys::MediaStreamConstraints::new();
    constraints.set_audio_media_track_constraints(&audio);
    let promise = media
        .get_user_media_with_constraints(&constraints)
        .map_err(|error| format!("getUserMedia: {}", describe(&error)))?;
    JsFuture::from(promise)
        .await
        .map_err(|error| format!("getUserMedia: {}", describe(&error)))?
        .dyn_into::<web_sys::MediaStream>()
        .map_err(|_| "getUserMedia resolved without a stream".to_string())
}

/// Register the processor from a blob URL, revoked once the module is in.
async fn register_processor(context: &web_sys::AudioContext) -> Result<(), String> {
    let worklet = context
        .audio_worklet()
        .map_err(|error| format!("AudioWorklet: {}", describe(&error)))?;
    let parts = js_sys::Array::of1(&JsValue::from_str(PROCESSOR_JS));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("text/javascript");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
        .map_err(|error| format!("capture processor blob: {}", describe(&error)))?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|error| format!("capture processor url: {}", describe(&error)))?;
    let loaded = match worklet.add_module(&url) {
        Ok(promise) => JsFuture::from(promise).await,
        Err(error) => Err(error),
    };
    let _ = web_sys::Url::revoke_object_url(&url);
    loaded
        .map(|_| ())
        .map_err(|error| format!("capture processor: {}", describe(&error)))
}

type Graph = (Connected, Option<TrackIdentity>);

fn build_graph(
    context: &web_sys::AudioContext,
    stream: &web_sys::MediaStream,
    request: &StreamRequest,
    writer: CaptureWriter,
) -> Result<Graph, String> {
    let shared = writer.shared();
    let options = web_sys::AudioWorkletNodeOptions::new();
    options.set_channel_count(u32::from(request.channels));
    options.set_channel_count_mode(if request.source_channel.is_some() {
        web_sys::ChannelCountMode::Max
    } else {
        web_sys::ChannelCountMode::Explicit
    });
    let processor_options = js_sys::Object::new();
    for (key, value) in [
        ("channels", u32::from(request.channels)),
        ("chunkFrames", request.chunk_frames),
        ("bufferCount", request.buffer_count),
    ] {
        js_sys::Reflect::set(&processor_options, &key.into(), &value.into())
            .map_err(|error| format!("capture processor options: {}", describe(&error)))?;
    }
    js_sys::Reflect::set(
        &processor_options,
        &"sourceChannel".into(),
        &request
            .source_channel
            .map_or(JsValue::NULL, |channel| u32::from(channel).into()),
    )
    .map_err(|error| format!("capture channel selection: {}", describe(&error)))?;
    options.set_processor_options(Some(&processor_options));
    let node = web_sys::AudioWorkletNode::new_with_options(context, "acacia-capture", &options)
        .map_err(|error| format!("capture node: {}", describe(&error)))?;
    let source = context
        .create_media_stream_source(stream)
        .map_err(|error| format!("microphone source: {}", describe(&error)))?;
    source
        .connect_with_audio_node(&node)
        .map_err(|error| format!("microphone source: {}", describe(&error)))?;
    // Connected to the destination so every browser pulls the node; the
    // processor leaves its output silent.
    node.connect_with_audio_node(&context.destination())
        .map_err(|error| format!("capture node: {}", describe(&error)))?;
    let port = node
        .port()
        .map_err(|error| format!("capture port: {}", describe(&error)))?;
    let lifecycle = lifecycle::Lifecycle::new(context, stream, &port, shared.clone())?;
    let on_block = block_writer(
        port.clone(),
        writer,
        request,
        context.clone(),
        lifecycle.gate.clone(),
    );
    port.set_onmessage(Some(on_block.as_ref().unchecked_ref()));
    let on_error = lost_reporter(&shared, "capture processor failed");
    node.set_onprocessorerror(Some(on_error.as_ref().unchecked_ref()));
    let identity = tracks(stream).first().map(|track| TrackIdentity {
        device_id: track
            .get_settings()
            .get_device_id()
            .filter(|id| !id.is_empty())
            .map(|id| format!("webaudio:{id}"))
            .unwrap_or_default(),
        label: track.label(),
    });
    let connected = Connected {
        stream: stream.clone(),
        source,
        node,
        port,
        _on_block: on_block,
        _on_error: on_error,
        lifecycle,
    };
    Ok((connected, identity))
}

fn lost_reporter(
    shared: &Arc<CaptureShared>,
    message: &'static str,
) -> Closure<dyn FnMut(web_sys::Event)> {
    let shared = Arc::clone(shared);
    Closure::<dyn FnMut(web_sys::Event)>::new(move |_| shared.report_lost(message.to_string()))
}

/// Copy each posted block into the ring and hand the buffer back for reuse.
fn block_writer(
    port: web_sys::MessagePort,
    mut writer: CaptureWriter,
    request: &StreamRequest,
    context: web_sys::AudioContext,
    gate: Rc<lifecycle::Gate>,
) -> Closure<dyn FnMut(web_sys::MessageEvent)> {
    let mut scratch = vec![0.0f32; request.chunk_frames as usize * usize::from(request.channels)];
    Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
        let data = event.data();
        let Ok(block) = js_sys::Reflect::get(&data, &"block".into())
            .and_then(|value| value.dyn_into::<js_sys::Float32Array>())
        else {
            return;
        };
        let epoch = js_sys::Reflect::get(&data, &"epoch".into())
            .ok()
            .and_then(|value| value.as_f64());
        if !gate.accepts(epoch) {
            let _ =
                port.post_message_with_transferable(&block, &js_sys::Array::of1(&block.buffer()));
            return;
        }
        let Some(time) = js_sys::Reflect::get(&data, &"time".into())
            .ok()
            .and_then(|value| value.as_f64())
            .filter(|value| value.is_finite() && *value >= 0.0)
        else {
            return;
        };
        let Some(dropped_frames) = js_sys::Reflect::get(&data, &"droppedFrames".into())
            .ok()
            .and_then(|value| value.as_f64())
            .filter(|value| value.is_finite() && *value >= 0.0 && value.fract() == 0.0)
        else {
            return;
        };
        if block.length() as usize != scratch.len() {
            return;
        }
        block.copy_to(&mut scratch);
        writer.skip_frames(dropped_frames as u64);
        writer.write_at(
            &scratch,
            CaptureTimestamp {
                host_time_nanos: (time * 1_000_000_000.0) as u64,
                callback_delay_nanos: ((context.current_time() - time).max(0.0) * 1_000_000_000.0)
                    as u64,
                source: AudioTimestampSource::AudioContext,
            },
        );
        let _ = port.post_message_with_transferable(&block, &js_sys::Array::of1(&block.buffer()));
    })
}
