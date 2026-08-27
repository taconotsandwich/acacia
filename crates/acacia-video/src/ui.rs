//! UI integration for the `<Video>` element.
//!
//! Two exclusive systems wire video into the existing UI paint pipeline:
//!
//! * [`ui_video_system`] (LateUpdate) scans each canvas DOM for `<video>`
//!   nodes, keeps a [`PlaybackSession`] per node in sync with its attributes
//!   (`src`, `loop`, `autoplay`, `playback-speed`, `data-playing`), ticks the
//!   session, and marks the node so the painter draws a quad.
//! * [`video_ui_bind_system`] (PreRender) uploads each changed frame into that
//!   surface's keyed UI texture.
//!
//! Everything here is presenter-side. Deciding what a session does lives in
//! [`crate::session`]; this module only translates authored markup into
//! commands and the resulting state back into attributes.

use std::time::Instant;

use crate::error::PlaybackError;
use crate::events::VideoEventKind;
use crate::instance::{SourceRequest, VideoState, VideoSurfaceId};
use crate::presentation::{parse_alignment, VideoFit, VideoPresentation};
use crate::session::{PlaybackSession, PlaybackState, Readiness};
use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui::{DomNode, UiDocumentStore};
use acacia_ui_layout::DirtyFlags;

pub use bind::video_ui_bind_system;
pub(crate) use bind::VideoUiScratch;
use bind::{restore_background, set_background_sentinel, video_sentinel};
use resolve::{load_clip, FailedSource};

mod bind;
mod resolve;

/// Tag (lowercased by html5ever) of the video element.
const VIDEO_TAG: &str = "video";

/// Name the surface behind a `<video>` node.
///
/// An authored `id` is what the document's author controls and what survives a
/// reorder or a hot reload, so it wins whenever the node carries one. Position
/// is the fallback, and a playback keyed that way moves with the index -- which
/// is why `VideoSurfaceId::is_stable` reports the difference rather than hiding
/// it.
fn surface_id(entity: Entity, node: &DomNode, dom_index: u32) -> VideoSurfaceId {
    match node.id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => VideoSurfaceId::authored(entity, id),
        None => VideoSurfaceId::positional(entity, dom_index),
    }
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn state_str(state: PlaybackState) -> &'static str {
    match state {
        PlaybackState::Stopped => "stopped",
        PlaybackState::Playing => "playing",
        PlaybackState::Paused => "paused",
    }
}

/// Set (or replace) a DOM node attribute.
fn set_node_attr(node: &mut DomNode, key: &str, value: String) {
    if let Some(existing) = node.attributes.iter_mut().find(|(k, _)| k == key) {
        existing.1 = value;
    } else {
        node.attributes.push((key.to_string(), value));
    }
}

/// Remove a DOM node attribute, returning its value if present (one-shot reads).
fn take_node_attr(node: &mut DomNode, key: &str) -> Option<String> {
    let pos = node.attributes.iter().position(|(k, _)| k == key)?;
    Some(node.attributes.remove(pos).1)
}

fn clear_transport_status(node: &mut DomNode) {
    node.attributes
        .retain(|(key, _)| key != "data-position" && key != "data-duration");
}

/// What a `<video>` node's attributes ask of its session this frame.
///
/// Kept from one frame to the next so that markup is applied when the author
/// changes it rather than on every frame. Deriving `PartialEq` rather than
/// comparing `speed` by hand is deliberate: the question is whether the
/// attribute says something different, and two parses of the same text do not.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuthoredSurface {
    src: String,
    looping: bool,
    autoplay: bool,
    speed: f32,
    playing: Option<String>,
    /// `None` where the markup names none, so that removing the attribute is a
    /// change back to the default rather than indistinguishable from never
    /// having written one.
    fit: Option<VideoFit>,
    align: Option<[f32; 2]>,
}

fn authored_surface(attrs: &[(String, String)]) -> AuthoredSurface {
    AuthoredSurface {
        src: attr(attrs, "src").unwrap_or("").to_string(),
        looping: attr(attrs, "loop") == Some("true"),
        autoplay: attr(attrs, "autoplay") == Some("true"),
        speed: attr(attrs, "playback-speed")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|speed| speed.is_finite())
            .unwrap_or(1.0),
        playing: attr(attrs, "data-playing").map(str::to_owned),
        fit: attr(attrs, "object-fit").and_then(VideoFit::from_name),
        align: attr(attrs, "object-position").and_then(parse_alignment),
    }
}

#[cfg(feature = "audio")]
type OptionalAudioState<'a> = Option<&'a acacia_audio::AudioState>;
#[cfg(not(feature = "audio"))]
type OptionalAudioState<'a> = ();

/// The mixer handles a session tick needs, for the voice this surface owns.
///
/// The surface key doubles as the voice id: it is already unique per live
/// surface and is what the paint pipeline keys the texture on, so one number
/// names the picture and the sound together.
#[cfg(feature = "audio")]
fn audio_tick<'a>(
    voice: u32,
    audio_state: OptionalAudioState<'a>,
    audio_clock: Option<&'a acacia_audio::AudioClock>,
    settings: crate::audio_settings::VideoAudioSettings,
) -> crate::session::AudioTick<'a> {
    Some(crate::session::AudioRoute {
        state: audio_state,
        clock: audio_clock,
        voice,
        settings,
    })
}

// Without `audio` the state handle is a unit placeholder that keeps one call
// shape across both builds, so the parameter goes unread there.
#[cfg_attr(not(feature = "audio"), allow(unused_variables))]
fn remove_session(
    state: &mut VideoState,
    id: &VideoSurfaceId,
    server: &AssetServer,
    audio_state: OptionalAudioState<'_>,
    transient: &mut std::collections::HashSet<VideoSurfaceId>,
) {
    let was_transient = transient.remove(id);
    let Some(session) = state.sessions.remove(id) else {
        return;
    };
    #[cfg(feature = "audio")]
    let session = {
        let mut session = session;
        crate::audio_route::stop_audio(&mut session, audio_state);
        session
    };
    let asset_id = session.clip().id();
    let release_transient = was_transient
        && !state
            .sessions
            .iter()
            .any(|(other_id, other)| transient.contains(other_id) && other.clip().id() == asset_id);
    drop(session);
    if release_transient {
        server.release(asset_id);
    }
}

/// LateUpdate: reconcile `<video>` DOM nodes with their sessions and tick them.
pub fn ui_video_system(world: &mut World) {
    let dt = world
        .get_resource::<Time>()
        .map_or(0.0, |t| f64::from(t.delta_secs()));

    let server_ptr: *const AssetServer = match world.get_resource::<AssetServer>() {
        Some(server) => &*server,
        None => return,
    };
    let state_ptr: *mut VideoState = match world.get_resource_mut::<VideoState>() {
        Some(state) => state,
        None => return,
    };
    // Audio is optional: route PCM + read the master clock only if both the
    // audio engine and clock are installed (else fall back to the dt clock).
    #[cfg(feature = "audio")]
    let audio_state_ptr: Option<*const acacia_audio::AudioState> = world
        .get_resource::<acacia_audio::AudioState>()
        .map(|s| &*s as *const _);
    #[cfg(feature = "audio")]
    let audio_clock_ptr: Option<*const acacia_audio::AudioClock> = world
        .get_resource::<acacia_audio::AudioClock>()
        .map(|c| &*c as *const _);
    let mut scratch = world
        .remove_resource::<VideoUiScratch>()
        .unwrap_or_default();
    scratch.seen_surfaces.clear();

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        world.insert_resource(scratch);
        return;
    };

    // SAFETY: AssetServer, VideoState, UiDocumentStore, AudioState and
    // AudioClock are distinct resources occupying separate slots; we never
    // borrow the same one twice, and only VideoState is mutated through its
    // pointer.
    let server = unsafe { &*server_ptr };
    let state = unsafe { &mut *state_ptr };
    #[cfg(feature = "audio")]
    let audio_state = audio_state_ptr.map(|p| unsafe { &*p });
    #[cfg(feature = "audio")]
    let audio_clock = audio_clock_ptr.map(|p| unsafe { &*p });
    #[cfg(not(feature = "audio"))]
    let audio_state = ();

    for (&entity, canvas) in store.iter_mut() {
        for i in 0..canvas.dom.nodes.len() {
            if canvas.dom.nodes[i].tag != VIDEO_TAG {
                continue;
            }
            let id = surface_id(entity, &canvas.dom.nodes[i], i as u32);
            scratch.seen_surfaces.insert(id.clone());
            scratch.dom_indices.insert(id.clone(), i as u32);
            let surface_key = scratch.key_for(&id);
            let markup = authored_surface(&canvas.dom.nodes[i].attributes);
            let previous = scratch.last_authored.insert(id.clone(), markup.clone());

            // The element existing is what makes the surface exist, so record it
            // before anything has played: a `<video>` with no source yet is
            // still one a game can bind to and hand a source to.
            state.observe(&id);

            // Presentation is applied before anything about the source is
            // decided, because it belongs to the box rather than to the clip: a
            // surface with no source yet still has a fit, and one whose source
            // failed keeps the one it was given. Edge-triggered for the reason
            // the transport below is -- markup that has not changed must not
            // undo a call a game made.
            if previous.as_ref().is_none_or(|was| was.fit != markup.fit) {
                state
                    .presentation_mut(&id)
                    .set_fit(markup.fit.unwrap_or_default());
            }
            if previous
                .as_ref()
                .is_none_or(|was| was.align != markup.align)
            {
                let [x, y] = markup
                    .align
                    .unwrap_or_else(|| VideoPresentation::default().alignment());
                state.presentation_mut(&id).set_alignment(x, y);
            }

            // A source handed over through the API replaces the markup's, and
            // holds until the author names a different one. The same rule the
            // transport follows below, for the same reason: markup that has not
            // changed must not undo a call a game made.
            if previous.as_ref().is_none_or(|was| was.src != markup.src) {
                state.clear_source_request(&id);
            }
            let mut authored = markup;
            match state.source_request(&id) {
                Some(SourceRequest::Set(src)) => authored.src.clone_from(src),
                Some(SourceRequest::Clear) => authored.src.clear(),
                None => {}
            }

            if authored.src.is_empty() {
                // Only a surface that had a session had something to lose. One
                // whose source never loaded is already blank, and its failure
                // said why.
                if state.sessions.contains_key(&id) {
                    state.raise(&id, VideoEventKind::SourceReplaced);
                }
                remove_session(state, &id, server, audio_state, &mut scratch.transient);
                scratch.failures.remove(&id);
                scratch.uploaded_revisions.remove(&surface_key);
                restore_background(&mut canvas.dom, i, &id, &mut scratch.previous_backgrounds);
                clear_transport_status(&mut canvas.dom.nodes[i]);
                set_node_attr(
                    &mut canvas.dom.nodes[i],
                    "data-state",
                    "stopped".to_string(),
                );
                continue;
            }

            // A source that failed is retried on a backoff, and immediately
            // once the file behind it changes.
            let failure_attempt = match scratch.failures.get(&id) {
                Some(failure) if failure.is_same_source(&authored.src) => {
                    if Instant::now() < failure.retry_at {
                        continue;
                    }
                    failure.attempts.saturating_add(1)
                }
                _ => 0,
            };
            scratch.failures.remove(&id);

            // (Re)create the session when missing or when `src` changed.
            let needs_load = state
                .sessions
                .get(&id)
                .is_none_or(|session| session.src() != authored.src);
            if needs_load {
                scratch.uploaded_revisions.remove(&surface_key);
                if state.sessions.contains_key(&id) {
                    state.raise(&id, VideoEventKind::SourceReplaced);
                }
                remove_session(state, &id, server, audio_state, &mut scratch.transient);
                match load_clip(server, &authored.src) {
                    Ok((handle, transient_asset)) => {
                        let mut session = PlaybackSession::new(handle, authored.src.clone());
                        if transient_asset {
                            scratch.transient.insert(id.clone());
                        }
                        if authored.autoplay {
                            session.play();
                        }
                        state.open(id.clone(), session);
                        // After `open`, so the event carries the generation of
                        // the source that is loading rather than the one it
                        // replaced.
                        state.raise(&id, VideoEventKind::SourceLoading);
                        set_background_sentinel(
                            &mut canvas.dom,
                            i,
                            &id,
                            surface_key,
                            &mut scratch.previous_backgrounds,
                        );
                    }
                    Err(message) => {
                        // Recorded on the surface as well as raised as an event:
                        // no session exists to hold it, and a game that polls
                        // rather than listens still has to be able to ask why
                        // the element is blank.
                        let error = PlaybackError::source(message);
                        state.fail(&id, error.clone());
                        state.raise(&id, VideoEventKind::Error(error));
                        scratch.failures.insert(
                            id.clone(),
                            FailedSource::capture(&authored.src, failure_attempt),
                        );
                        restore_background(
                            &mut canvas.dom,
                            i,
                            &id,
                            &mut scratch.previous_backgrounds,
                        );
                        clear_transport_status(&mut canvas.dom.nodes[i]);
                        set_node_attr(&mut canvas.dom.nodes[i], "data-state", "error".to_string());
                        continue;
                    }
                }
            }

            let sentinel = video_sentinel(surface_key);
            if state.sessions.contains_key(&id)
                && attr(&canvas.dom.nodes[i].attributes, "style:background-image")
                    != Some(sentinel.as_str())
            {
                scratch.previous_backgrounds.remove(&id);
                set_background_sentinel(
                    &mut canvas.dom,
                    i,
                    &id,
                    surface_key,
                    &mut scratch.previous_backgrounds,
                );
            }

            // Read before the session borrow: the settings live on the
            // surface, and the tick that applies them takes the state mutably.
            #[cfg(feature = "audio")]
            let audio_settings = state.audio_settings(&id);
            let Some(session) = state.sessions.get_mut(&id) else {
                continue;
            };

            // Authored transport is applied when the author changes it, not on
            // every frame. Re-applying it every frame would make the markup the
            // only thing able to drive a session: a `play()` from game code
            // would be undone before the next frame drew, and the typed
            // transport API would be a suggestion rather than a contract. A
            // session that was just created has nothing to compare against and
            // takes all of it.
            let previous = if needs_load { None } else { previous };
            if previous
                .as_ref()
                .is_none_or(|was| was.looping != authored.looping)
            {
                session.set_looping(authored.looping);
            }
            if previous
                .as_ref()
                .is_none_or(|was| was.speed != authored.speed)
            {
                session.set_speed(authored.speed);
            }
            if previous
                .as_ref()
                .is_none_or(|was| was.playing != authored.playing)
            {
                apply_play_state(session, authored.playing.as_deref());
            }

            // A seek is consumed only once the clip can say how long it is;
            // until then the attribute stays on the node and is read again.
            if session.readiness() == Readiness::Ready {
                if let Some(seek_str) = take_node_attr(&mut canvas.dom.nodes[i], "data-seek") {
                    if let Ok(secs) = seek_str.parse::<f64>() {
                        session.seek(secs);
                    }
                    canvas.dom.mark_dirty(i as u32, DirtyFlags::PAINT_DIRTY);
                }
            }

            #[cfg(feature = "audio")]
            let update = session.tick(
                dt,
                audio_tick(surface_key, audio_state, audio_clock, audio_settings),
            );
            #[cfg(not(feature = "audio"))]
            let update = session.tick(dt, ());

            // Read while the session is still here. The failed arm below tears
            // it down, and this is the last moment it can say why -- and
            // raising events takes the borrow this holds, so the transport
            // readings the ready arm writes out come off it now too.
            let failure = session.last_error().cloned();
            let position = session.position();
            let duration = session.duration();
            let state_name = state_str(session.state());

            let ended = update.events.contains(&VideoEventKind::Ended);
            for kind in update.events {
                state.raise(&id, kind);
            }
            if ended {
                set_node_attr(
                    &mut canvas.dom.nodes[i],
                    "data-playing",
                    "false".to_string(),
                );
            }

            match update.readiness {
                Readiness::Loading => {
                    scratch.uploaded_revisions.remove(&surface_key);
                    clear_transport_status(&mut canvas.dom.nodes[i]);
                    set_node_attr(
                        &mut canvas.dom.nodes[i],
                        "data-state",
                        "loading".to_string(),
                    );
                }
                Readiness::Ready => {
                    let node = &mut canvas.dom.nodes[i];
                    set_node_attr(node, "data-position", format!("{position:.6}"));
                    set_node_attr(node, "data-duration", format!("{duration:.6}"));
                    set_node_attr(node, "data-state", state_name.to_string());
                }
                Readiness::Failed => {
                    scratch.failures.insert(
                        id.clone(),
                        FailedSource::capture(&authored.src, failure_attempt),
                    );
                    set_node_attr(&mut canvas.dom.nodes[i], "data-state", "error".to_string());
                    // The session is about to go; its reason has to stay behind,
                    // or a game polling the surface finds nothing at all one
                    // frame after a failure was reported.
                    if let Some(error) = failure {
                        state.fail(&id, error);
                    }
                    remove_session(state, &id, server, audio_state, &mut scratch.transient);
                    scratch.uploaded_revisions.remove(&surface_key);
                    restore_background(&mut canvas.dom, i, &id, &mut scratch.previous_backgrounds);
                    clear_transport_status(&mut canvas.dom.nodes[i]);
                }
            }
        }
    }

    // Over the surfaces rather than the sessions: a surface whose source failed
    // has a record and no session, and it has to be swept too or it outlives the
    // element it belongs to.
    let removed: Vec<VideoSurfaceId> = state
        .surface_ids()
        .filter(|id| !scratch.seen_surfaces.contains(id))
        .cloned()
        .collect();
    for id in removed {
        remove_session(state, &id, server, audio_state, &mut scratch.transient);
        // The element is gone rather than reloaded, so what is remembered about
        // the surface goes with it. `remove_session` keeps the record, because a
        // source change comes through there too and has to keep counting.
        state.forget(&id);
        // The surface is gone from the document, so its identity no longer
        // resolves to a node. Last frame's index is the only way back, and it
        // is safe to be wrong about: `restore_background` only touches an
        // attribute this crate wrote.
        let Some(dom_index) = scratch.dom_indices.get(&id).copied() else {
            continue;
        };
        if let Some(canvas) = store.get_mut(id.entity()) {
            if (dom_index as usize) < canvas.dom.nodes.len() {
                restore_background(
                    &mut canvas.dom,
                    dom_index as usize,
                    &id,
                    &mut scratch.previous_backgrounds,
                );
            }
        }
    }
    scratch
        .surface_keys
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch
        .previous_backgrounds
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch
        .dom_indices
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch
        .failures
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch
        .last_authored
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch
        .transient
        .retain(|id| scratch.seen_surfaces.contains(id));
    scratch.seen_surfaces.clear();
    world.insert_resource(scratch);
}

/// Apply the `data-playing` command. What the transport does with it is
/// reported by the session's own transport events, not from here.
fn apply_play_state(session: &mut PlaybackSession, playing_attr: Option<&str>) {
    match playing_attr {
        Some("true") => session.play(),
        Some("false") => session.pause(),
        Some("stopped") => session.stop(),
        _ => {}
    }
}

#[cfg(test)]
#[path = "tests/ui/mod.rs"]
mod tests;
