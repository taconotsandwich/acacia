//! One frame of every mounted `<video>` element.
//!
//! acacia-ui hands this package the elements it owns; this module keeps one
//! [`VideoPlayback`] per element in step with what the element says, applies
//! whatever transport was queued for it, advances its clock and asks its worker
//! for the frame that covers the new position.

use std::collections::hash_map::Entry;
use std::time::Instant;

use acacia_loader::{AssetServer, HandleState};
use acacia_ui::{UiExtensionElement, UiExtensionElements, UiExtensionFrame};
use acacia_ui_paint::UiDynamicSourceFormat;

use crate::events::{VideoEvent, VideoEventKind};
use crate::instance::{PlaybackState, SurfaceId, VideoPlayback, VideoState};
use crate::stream::StreamState;

use super::transport::{self, VideoCommand};
use super::{load_clip, remove_playback, FailedSource, OptionalAudioState, UiVideoStreams};

#[cfg(feature = "audio")]
type OptionalAudioClock<'a> = Option<&'a acacia_audio::AudioClock>;

/// Everything one element's update needs that is not its own state.
struct Ctx<'a> {
    server: &'a AssetServer,
    audio_state: OptionalAudioState<'a>,
    #[cfg(feature = "audio")]
    audio_clock: OptionalAudioClock<'a>,
    dt: f64,
}

/// What one `<video>` element says it wants, this frame.
struct Attributes {
    src: String,
    looping: bool,
    autoplay: bool,
    speed: f32,
}

/// Advance every `<video>` element this extension owns.
pub(super) fn advance_elements(frame: &mut UiExtensionFrame<'_>) {
    let dt = super::delta_seconds(frame);
    let Some(mut state) = frame.world.remove_resource::<VideoState>() else {
        return;
    };
    let Some(mut streams) = frame.world.remove_resource::<UiVideoStreams>() else {
        frame.world.insert_resource(state);
        return;
    };
    {
        let server = frame.world.get_resource::<AssetServer>();
        // Audio is optional: PCM is routed and the master clock read only when
        // both the engine and the clock are installed, else the dt clock drives
        // playback on its own.
        #[cfg(feature = "audio")]
        let audio = frame.world.get_resource::<acacia_audio::AudioState>();
        #[cfg(feature = "audio")]
        let clock = frame.world.get_resource::<acacia_audio::AudioClock>();
        if let Some(server) = server.as_deref() {
            #[cfg(feature = "audio")]
            let audio_state = audio.as_deref();
            #[cfg(not(feature = "audio"))]
            let audio_state = ();
            let ctx = Ctx {
                server,
                audio_state,
                #[cfg(feature = "audio")]
                audio_clock: clock.as_deref(),
                dt,
            };
            let elements = &mut frame.elements;
            let mut commands = Vec::new();
            for index in 0..elements.len() {
                let Some(element) = elements.get(index) else {
                    continue;
                };
                advance_element(
                    elements,
                    &ctx,
                    &mut state,
                    &mut streams,
                    &mut commands,
                    element,
                );
            }
        }
    }
    frame.world.insert_resource(streams);
    frame.world.insert_resource(state);
}

/// The element's own values, with the empty string standing for an absent one.
fn read_attributes(
    elements: &UiExtensionElements<'_>,
    element: UiExtensionElement,
) -> Option<Attributes> {
    let read = |name: &str| -> Option<String> {
        elements
            .value(element, name)
            .ok()
            .flatten()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    // A handle that no longer resolves refuses every read, which is how a
    // departing element drops out of the update before its unmount runs.
    elements.value(element, "src").ok()?;
    Some(Attributes {
        src: read("src").unwrap_or_default(),
        looping: read("loop").as_deref() == Some("true"),
        autoplay: read("autoplay").as_deref() == Some("true"),
        speed: read("playback-speed")
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|speed| speed.is_finite())
            .unwrap_or(1.0),
    })
}

/// Give the element a dynamic image source if it has none, so the painter draws
/// decoded frames in place of a catalog `background-image`.
fn ensure_dynamic_source(elements: &mut UiExtensionElements<'_>, element: UiExtensionElement) {
    if matches!(elements.dynamic_image(element), Ok(None)) {
        let _ = elements.attach_dynamic_image(element, UiDynamicSourceFormat::Rgba8);
    }
}

fn advance_element(
    elements: &mut UiExtensionElements<'_>,
    ctx: &Ctx<'_>,
    state: &mut VideoState,
    streams: &mut UiVideoStreams,
    commands: &mut Vec<VideoCommand>,
    element: UiExtensionElement,
) {
    let id: SurfaceId = (element.canvas, element.node);
    let Some(attrs) = read_attributes(elements, element) else {
        return;
    };
    streams.take_commands(id, commands);

    if attrs.src.is_empty() {
        remove_playback(state, id, ctx.server, ctx.audio_state);
        streams.forget(id);
        let _ = elements.detach_dynamic_image(element);
        return;
    }

    // A source that just failed is retried on a backoff rather than on every
    // frame, so a missing file does not spin the loader.
    let failure_attempt = match streams.failures.get(&id) {
        Some(failure) if failure.is_same_source(&attrs.src) => {
            if Instant::now() < failure.retry_at {
                return;
            }
            failure.attempts.saturating_add(1)
        }
        _ => 0,
    };
    streams.failures.remove(&id);

    // (Re)create the playback when missing or when `src` changed.
    if state
        .playbacks
        .get(&id)
        .is_none_or(|pb| pb.src != attrs.src)
    {
        streams.map.remove(&id);
        remove_playback(state, id, ctx.server, ctx.audio_state);
        match load_clip(ctx.server, &attrs.src) {
            Ok((handle, transient_asset)) => {
                let mut pb = VideoPlayback::new(handle, attrs.src.clone());
                pb.transient_asset = transient_asset;
                if attrs.autoplay {
                    pb.state = PlaybackState::Playing;
                }
                state.playbacks.insert(id, pb);
            }
            Err(message) => {
                state.events.push(VideoEvent {
                    entity: element.canvas,
                    dom_index: element.node,
                    kind: VideoEventKind::Error(message),
                });
                state.playbacks.remove(&id);
                streams
                    .failures
                    .insert(id, FailedSource::capture(&attrs.src, failure_attempt));
                let _ = elements.detach_dynamic_image(element);
                return;
            }
        }
    }

    if state.playbacks.contains_key(&id) {
        ensure_dynamic_source(elements, element);
    }

    let voice = streams.voice_for(id);
    let mut playback_failed = false;
    {
        let Some(pb) = state.playbacks.get_mut(&id) else {
            return;
        };
        let mut stream_seek = false;
        pb.looping = attrs.looping;
        pb.speed = attrs.speed.max(0.0);
        let requested_seek = transport::apply_commands(pb, commands);

        match pb.clip.state() {
            HandleState::Failed | HandleState::Missing => {
                let detail = pb
                    .clip
                    .error()
                    .map(|error| error.to_string())
                    .unwrap_or_else(|| "video asset is missing".to_string());
                let src = &attrs.src;
                state.events.push(VideoEvent {
                    entity: element.canvas,
                    dom_index: element.node,
                    kind: VideoEventKind::Error(format!(
                        "load video asset '{src}' failed: {detail}"
                    )),
                });
                pb.state = PlaybackState::Stopped;
                playback_failed = true;
                streams
                    .failures
                    .insert(id, FailedSource::capture(&attrs.src, failure_attempt));
                #[cfg(feature = "audio")]
                crate::audio_route::stop_audio(pb, ctx.audio_state);
            }
            HandleState::NotLoaded | HandleState::Loading => {
                streams.map.remove(&id);
                #[cfg(feature = "audio")]
                crate::audio_route::stop_audio(pb, ctx.audio_state);
                return;
            }
            HandleState::Loaded => {}
        }

        if !playback_failed {
            let Some(clip) = pb.clip.get() else {
                return;
            };
            if streams
                .map
                .get(&id)
                .is_some_and(|stream| !stream.matches_clip(&clip))
            {
                streams.map.remove(&id);
                #[cfg(feature = "audio")]
                crate::audio_route::stop_audio(pb, ctx.audio_state);
            }
            // Playing again after a completed non-looping run starts from the
            // beginning rather than immediately ending again.
            if pb.state == PlaybackState::Playing
                && clip.duration.is_finite()
                && clip.duration > 0.0
                && pb.clock >= clip.duration
            {
                pb.seek(0.0, clip.duration);
                stream_seek = true;
                #[cfg(feature = "audio")]
                crate::audio_route::reset_audio_after_seek(pb, ctx.audio_state);
            }

            if let Some(seconds) = requested_seek {
                pb.seek(seconds, clip.duration);
                stream_seek = true;
                #[cfg(feature = "audio")]
                crate::audio_route::reset_audio_after_seek(pb, ctx.audio_state);
            }

            #[cfg(feature = "audio")]
            let master_seconds = crate::audio_route::route_audio_and_master(
                pb,
                &clip,
                voice,
                ctx.audio_state,
                ctx.audio_clock,
            );
            #[cfg(not(feature = "audio"))]
            let master_seconds: Option<f64> = {
                let _ = voice;
                None
            };

            let lifecycle = pb.advance_synced(master_seconds, ctx.dt, clip.duration);
            let ended = lifecycle
                .iter()
                .any(|kind| matches!(kind, VideoEventKind::Ended));
            for kind in lifecycle {
                state.events.push(VideoEvent {
                    entity: element.canvas,
                    dom_index: element.node,
                    kind,
                });
            }

            if ended {
                pb.started_emitted = false;
                #[cfg(feature = "audio")]
                crate::audio_route::stop_audio(pb, ctx.audio_state);
            }

            let stream_result = match streams.map.entry(id) {
                Entry::Occupied(mut entry) => {
                    let stream = entry.get_mut();
                    let request = if stream_seek {
                        stream.seek_frame(pb.clock)
                    } else {
                        stream.poll_frame(pb.clock)
                    };
                    request.map(|_| stream.current().is_some())
                }
                Entry::Vacant(entry) => match StreamState::for_clip(clip.clone()) {
                    Ok(mut stream) => {
                        let result = stream
                            .poll_frame(pb.clock)
                            .map(|_| stream.current().is_some());
                        if result.is_ok() {
                            entry.insert(stream);
                        }
                        result
                    }
                    Err(error) => Err(error),
                },
            };
            match stream_result {
                Err(error) => {
                    state.events.push(VideoEvent {
                        entity: element.canvas,
                        dom_index: element.node,
                        kind: VideoEventKind::Error(error.to_string()),
                    });
                    pb.state = PlaybackState::Stopped;
                    playback_failed = true;
                    streams.map.remove(&id);
                    streams
                        .failures
                        .insert(id, FailedSource::capture(&attrs.src, failure_attempt));
                    #[cfg(feature = "audio")]
                    crate::audio_route::stop_audio(pb, ctx.audio_state);
                }
                Ok(has_frame) => {
                    if has_frame && pb.state == PlaybackState::Playing && !pb.started_emitted {
                        state.events.push(VideoEvent {
                            entity: element.canvas,
                            dom_index: element.node,
                            kind: VideoEventKind::Started,
                        });
                        pb.started_emitted = true;
                    }
                }
            }
        }
    }

    if playback_failed {
        remove_playback(state, id, ctx.server, ctx.audio_state);
        let _ = elements.detach_dynamic_image(element);
    }
}
