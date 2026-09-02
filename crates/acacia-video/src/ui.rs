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
use crate::presentation::VideoPresentation;
use crate::session::{PlaybackSession, PlaybackState, Readiness};
use acacia_app::Time;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui::UiDocumentStore;
use acacia_ui_layout::DirtyFlags;

pub use bind::video_ui_bind_system;
pub(crate) use bind::VideoUiScratch;
use bind::{apply_background, background_value, Showing};
pub(crate) use markup::AuthoredSurface;
use markup::{
    apply_play_state, authored_surface, clear_transport_status, set_node_attr, state_str,
    surface_id, take_node_attr,
};
use resolve::{load_clip, FailedSource};
use visibility::element_is_visible;

mod bind;
mod markup;
mod resolve;
mod visibility;

/// Tag (lowercased by html5ever) of the video element.
const VIDEO_TAG: &str = "video";

/// Put this surface's element on what it should be showing, and record whether
/// that picture needs to be on the GPU.
///
/// One call per surface per frame, made once the readiness is known. The
/// alternative -- each arm reaching for the background it happens to want -- is
/// how an element ends up showing a poster over a playing clip because one path
/// forgot to take it back.
///
/// [`Showing`] is decided from the session's readiness alone, so a surface
/// whose frames the GPU is refusing keeps asking for the picture rather than
/// falling back to the error still. That is required rather than an oversight:
/// only a surface in `Picture` is uploaded to, so switching it to `Failed`
/// would stop the retry that is the only way out of a transient refusal, and
/// the surface would stay blank for good.
///
/// `visible` gates only the upload, never the background. What an element shows
/// and whether anyone can see it are two questions, and folding them together
/// would rewrite a hidden surface's background to its poster -- dirtying the
/// node on every hide and every unhide, to change what nobody is looking at.
/// A hidden surface releases its plane textures instead, which
/// [`video_ui_bind_system`] does for any surface it is not told about; the seek
/// that a resume takes produces a new revision anyway, so the upload it costs
/// was going to happen.
///
/// The surface key is derived rather than passed. It is a function of the
/// identity already here, and a caller free to hand over a different one is
/// two owners of one fact waiting to disagree.
fn show(
    dom: &mut acacia_ui::DomTree,
    index: usize,
    id: &VideoSurfaceId,
    showing: Showing,
    visible: bool,
    state: &VideoState,
    scratch: &mut VideoUiScratch,
) {
    let key = scratch.key_for(id);
    if showing == Showing::Picture && visible {
        scratch.showing_picture.insert(key);
    }
    let value = background_value(showing, key, state.poster(id), state.error_poster(id));
    apply_background(dom, index, id, value, &mut scratch.backgrounds);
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
    // The visibility policy asks whether the canvas's window is minimized. A
    // world with no window states -- every headless test, and the offscreen
    // editor frames -- reports every surface visible, which is the direction an
    // unknown has to resolve in: see `visibility`.
    let windows_ptr: Option<*const acacia_window::Windows> = world
        .get_resource::<acacia_window::Windows>()
        .map(|windows| &*windows as *const _);
    let mut scratch = world
        .remove_resource::<VideoUiScratch>()
        .unwrap_or_default();
    scratch.seen_surfaces.clear();
    scratch.showing_picture.clear();

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        world.insert_resource(scratch);
        return;
    };

    // SAFETY: AssetServer, VideoState, UiDocumentStore, Windows, AudioState
    // and AudioClock are distinct resources occupying separate slots; we never
    // borrow the same one twice, and only VideoState is mutated through its
    // pointer.
    let server = unsafe { &*server_ptr };
    let state = unsafe { &mut *state_ptr };
    let windows = windows_ptr.map(|windows| unsafe { &*windows });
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
            // Read before anything in this loop writes to the node, because it
            // is a question about the document the painter is about to draw
            // rather than about the attributes written back to it below.
            let visible = element_is_visible(canvas, i as u32, windows);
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
            if previous
                .as_ref()
                .is_none_or(|was| was.poster != markup.poster)
            {
                state.set_poster(&id, markup.poster.clone());
            }
            if previous
                .as_ref()
                .is_none_or(|was| was.error_poster != markup.error_poster)
            {
                state.set_error_poster(&id, markup.error_poster.clone());
            }
            if previous
                .as_ref()
                .is_none_or(|was| was.poster_when_stopped != markup.poster_when_stopped)
            {
                state
                    .presentation_mut(&id)
                    .set_poster_when_stopped(markup.poster_when_stopped.unwrap_or(false));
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
                // A blank element is the poster's moment like any other, so a
                // source that was cleared or never named falls back to the
                // still rather than to nothing at all.
                show(
                    &mut canvas.dom,
                    i,
                    &id,
                    Showing::Nothing,
                    visible,
                    state,
                    &mut scratch,
                );
                clear_transport_status(&mut canvas.dom.nodes[i]);
                set_node_attr(
                    &mut canvas.dom.nodes[i],
                    "data-state",
                    "stopped".to_string(),
                );
                continue;
            }
            if let Some(session) = state
                .sessions
                .get(&id)
                .filter(|session| session.src() == authored.src)
            {
                let asset_id = session.clip().id();
                if let Some(watched) = scratch.watched_sources.get_mut(&asset_id) {
                    if let Err(error) = watched.reload_if_changed(session.clip(), &authored.src) {
                        tracing::warn!(%error, "video filesystem hot reload refused");
                    }
                }
            }
            // A failed source is retried on a backoff, immediately after its
            // file changes.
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
                match load_clip(server, state.filesystem_sources(), &authored.src) {
                    Ok(loaded) => {
                        let asset_id = loaded.handle.id();
                        if let Some(watched) = loaded.watched {
                            scratch.watched_sources.entry(asset_id).or_insert(watched);
                        }
                        let mut session = PlaybackSession::new(
                            loaded.handle,
                            authored.src.clone(),
                            state.budget(),
                        );
                        if loaded.transient {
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
                    }
                    Err((message, path)) => {
                        // Recorded on the surface as well as raised as an event:
                        // no session exists to hold it, and a game that polls
                        // rather than listens still has to be able to ask why
                        // the element is blank.
                        let error = PlaybackError::source(message);
                        state.fail(&id, error.clone());
                        state.raise(&id, VideoEventKind::Error(error));
                        scratch.failures.insert(
                            id.clone(),
                            FailedSource::capture(&authored.src, path, failure_attempt),
                        );
                        show(
                            &mut canvas.dom,
                            i,
                            &id,
                            Showing::Failed,
                            visible,
                            state,
                            &mut scratch,
                        );
                        clear_transport_status(&mut canvas.dom.nodes[i]);
                        set_node_attr(&mut canvas.dom.nodes[i], "data-state", "error".to_string());
                        continue;
                    }
                }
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

            // Told every tick rather than on the edge, because the presenter
            // is what knows and the session is what remembers: `visible` is
            // recomputed from scratch each frame and the edge that matters --
            // wanting the picture again, which has to seek rather than poll --
            // is the session's to notice.
            session.set_picture_wanted(visible);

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
            let transport = session.state();
            let state_name = state_str(transport);
            let has_picture = session.presented().is_some();

            // A hot reload replaced the clip under this surface. The session
            // has already torn its decoder and its voice down; moving the
            // surface's source generation is the half only the presenter can
            // do, and it is reported exactly the way a `src` change is -- the
            // generation that ended, then the one that arrived, each carrying
            // the number that belongs to it.
            if update.reloaded {
                // The replacement's revisions count from one again, so a
                // surface that had uploaded revision one would take the new
                // frame for the frame it is already showing.
                scratch.uploaded_revisions.remove(&surface_key);
                state.raise(&id, VideoEventKind::SourceReplaced);
                state.reload(&id);
                state.raise(&id, VideoEventKind::SourceLoading);
            }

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
                    show(
                        &mut canvas.dom,
                        i,
                        &id,
                        Showing::Nothing,
                        visible,
                        state,
                        &mut scratch,
                    );
                    clear_transport_status(&mut canvas.dom.nodes[i]);
                    set_node_attr(
                        &mut canvas.dom.nodes[i],
                        "data-state",
                        "loading".to_string(),
                    );
                }
                Readiness::Ready => {
                    // A stopped surface still holds a picture; whether it shows
                    // one is the only thing this asks.
                    let showing = if has_picture
                        && !(transport == PlaybackState::Stopped
                            && state.presentation(&id).poster_when_stopped())
                    {
                        Showing::Picture
                    } else {
                        Showing::Nothing
                    };
                    show(
                        &mut canvas.dom,
                        i,
                        &id,
                        showing,
                        visible,
                        state,
                        &mut scratch,
                    );
                    let node = &mut canvas.dom.nodes[i];
                    set_node_attr(node, "data-position", format!("{position:.6}"));
                    set_node_attr(node, "data-duration", format!("{duration:.6}"));
                    set_node_attr(node, "data-state", state_name.to_string());
                }
                Readiness::Failed => {
                    // The same path `load_clip` would have read, so the retry
                    // notices the author fixing the file. A catalog key and a
                    // path outside every approved root both answer `None`, and
                    // neither is stat-ed.
                    let path = state.filesystem_sources().resolve(&authored.src);
                    scratch.failures.insert(
                        id.clone(),
                        FailedSource::capture(&authored.src, path, failure_attempt),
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
                    show(
                        &mut canvas.dom,
                        i,
                        &id,
                        Showing::Failed,
                        visible,
                        state,
                        &mut scratch,
                    );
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
        // is safe to be wrong about: handing the background back only touches an
        // attribute this crate wrote.
        let Some(dom_index) = scratch.dom_indices.get(&id).copied() else {
            continue;
        };
        if let Some(canvas) = store.get_mut(id.entity()) {
            if (dom_index as usize) < canvas.dom.nodes.len() {
                apply_background(
                    &mut canvas.dom,
                    dom_index as usize,
                    &id,
                    None,
                    &mut scratch.backgrounds,
                );
            }
        }
    }
    scratch
        .surface_keys
        .retain(|id, _| scratch.seen_surfaces.contains(id));
    scratch
        .backgrounds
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
    scratch.watched_sources.retain(|asset_id, _| {
        state
            .sessions
            .iter()
            .any(|(id, session)| scratch.transient.contains(id) && session.clip().id() == *asset_id)
    });
    scratch.seen_surfaces.clear();
    world.insert_resource(scratch);
}

#[cfg(test)]
#[path = "tests/ui/mod.rs"]
mod tests;
