use std::time::Instant;

use acacia_app::Time;
use acacia_loader::AssetServer;
use acacia_ui::UiExtensionFrame;

use crate::error::PlaybackError;
use crate::events::VideoEventKind;
use crate::instance::{SourceRequest, VideoState, VideoSurfaceId};
use crate::session::{PlaybackSession, PlaybackState, Readiness};

use super::VideoUiScratch;
use super::markup::{authored_surface, surface_id};
use super::presentation::{Showing, show};
use super::resolve::{FailedSource, load_clip};
use super::session_lifecycle::remove_session;

pub(super) fn update(frame: &mut UiExtensionFrame<'_>) {
    let world = &mut *frame.world;
    let elements = &mut frame.elements;
    let dt = world
        .get_resource::<Time>()
        .map_or(0.0, |time| f64::from(time.delta_secs()));
    let Some(mut state) = world.remove_resource::<VideoState>() else {
        return;
    };
    let mut scratch = world
        .remove_resource::<VideoUiScratch>()
        .unwrap_or_default();
    {
        let Some(server) = world.get_resource::<AssetServer>() else {
            world.insert_resource(state);
            world.insert_resource(scratch);
            return;
        };
        let server = &*server;
        let windows = world.get_resource::<acacia_window::Windows>();
        #[cfg(feature = "audio")]
        let audio = world.get_resource::<acacia_audio::AudioState>();
        #[cfg(feature = "audio")]
        let clock = world.get_resource::<acacia_audio::AudioClock>();
        #[cfg(feature = "audio")]
        let audio_state = audio.as_deref();
        #[cfg(feature = "audio")]
        let audio_clock = clock.as_deref();
        #[cfg(not(feature = "audio"))]
        let audio_state = ();
        let state = &mut state;
        scratch.seen_surfaces.clear();
        scratch.showing_picture.clear();
        scratch.apply_presentation(state);

        for index in 0..elements.len() {
            let Some(element) = elements.get(index) else {
                continue;
            };
            let id = surface_id(elements, element);
            scratch.seen_surfaces.insert(id.clone());
            scratch.elements.insert(id.clone(), element);
            #[cfg_attr(not(feature = "audio"), allow(unused_variables))]
            let surface_key = scratch.key_for(&id);
            let visible = elements
                .picture_is_visible(element, windows.as_deref())
                .unwrap_or(false);
            let markup = authored_surface(elements, element);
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
                match markup.fit {
                    Some(fit) => state.presentation_mut(&id).set_fit(fit),
                    None => state.presentation_mut(&id).clear_fit(),
                }
            }
            if previous
                .as_ref()
                .is_none_or(|was| was.align != markup.align)
            {
                match markup.align {
                    Some([x, y]) => state.presentation_mut(&id).set_alignment(x, y),
                    None => state.presentation_mut(&id).clear_alignment(),
                }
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
                let had_session = state.sessions.contains_key(&id);
                if remove_session(state, &id, server, audio_state, &mut scratch.transient)
                    && had_session
                {
                    state.raise(&id, VideoEventKind::SourceReplaced);
                }
                scratch.failures.remove(&id);
                scratch.invalidate(&id);
                // A blank element is the poster's moment like any other, so a
                // source that was cleared or never named falls back to the
                // still rather than to nothing at all.
                show(
                    elements,
                    element,
                    &id,
                    Showing::Nothing,
                    visible,
                    state,
                    &mut scratch,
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
                        show(
                            elements,
                            element,
                            &id,
                            Showing::Failed,
                            visible,
                            state,
                            &mut scratch,
                        );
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
                scratch.invalidate(&id);
                let replacing = state.sessions.contains_key(&id);
                if !remove_session(state, &id, server, audio_state, &mut scratch.transient) {
                    continue;
                }
                if replacing {
                    state.raise(&id, VideoEventKind::SourceReplaced);
                }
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
                            elements,
                            element,
                            &id,
                            Showing::Failed,
                            visible,
                            state,
                            &mut scratch,
                        );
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
            // Told every tick rather than on the edge, because the presenter
            // is what knows and the session is what remembers: `visible` is
            // recomputed from scratch each frame and the edge that matters --
            // wanting the picture again, which has to seek rather than poll --
            // is the session's to notice.
            session.set_picture_wanted(visible);

            #[cfg(feature = "audio")]
            let update = session.tick(
                dt,
                Some(crate::session::AudioRoute {
                    state: audio_state,
                    clock: audio_clock,
                    voice: surface_key,
                    settings: audio_settings,
                }),
            );
            #[cfg(not(feature = "audio"))]
            let update = session.tick(dt, ());

            // Read while the session is still here. The failed arm below tears
            // it down, and this is the last moment it can say why -- and
            // raising events takes the borrow this holds, so the transport
            // readings the ready arm writes out come off it now too.
            let failure = session.last_error().cloned();
            let transport = session.state();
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
                scratch.invalidate(&id);
                state.raise(&id, VideoEventKind::SourceReplaced);
                state.reload(&id);
                state.raise(&id, VideoEventKind::SourceLoading);
            }

            for kind in update.events {
                state.raise(&id, kind);
            }

            match update.readiness {
                Readiness::Loading => {
                    scratch.invalidate(&id);
                    show(
                        elements,
                        element,
                        &id,
                        Showing::Nothing,
                        visible,
                        state,
                        &mut scratch,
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
                        elements,
                        element,
                        &id,
                        showing,
                        visible,
                        state,
                        &mut scratch,
                    );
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
                    // The session is about to go; its reason has to stay behind,
                    // or a game polling the surface finds nothing at all one
                    // frame after a failure was reported.
                    if let Some(error) = failure {
                        state.fail(&id, error);
                    }
                    remove_session(state, &id, server, audio_state, &mut scratch.transient);
                    scratch.invalidate(&id);
                    show(
                        elements,
                        element,
                        &id,
                        Showing::Failed,
                        visible,
                        state,
                        &mut scratch,
                    );
                }
            }
        }
        let removed: Vec<VideoSurfaceId> = state
            .surface_ids()
            .filter(|id| !scratch.seen_surfaces.contains(id))
            .cloned()
            .collect();
        for id in removed {
            if remove_session(state, &id, server, audio_state, &mut scratch.transient) {
                state.forget(&id);
                scratch.invalidate(&id);
            }
        }
        // A pending audio stop retains its voice identity until the queue accepts
        // it. Reusing that number earlier could stop a newly mounted surface.
        scratch
            .surface_keys
            .retain(|id, _| scratch.seen_surfaces.contains(id) || state.sessions.contains_key(id));
        scratch
            .elements
            .retain(|id, _| scratch.seen_surfaces.contains(id));
        scratch
            .failures
            .retain(|id, _| scratch.seen_surfaces.contains(id));
        scratch
            .last_authored
            .retain(|id, _| scratch.seen_surfaces.contains(id));
        scratch
            .transient
            .retain(|id| scratch.seen_surfaces.contains(id) || state.sessions.contains_key(id));
        scratch.watched_sources.retain(|asset_id, _| {
            state.sessions.iter().any(|(id, session)| {
                scratch.transient.contains(id) && session.clip().id() == *asset_id
            })
        });
        scratch.seen_surfaces.clear();
    }
    world.insert_resource(state);
    world.insert_resource(scratch);
}
