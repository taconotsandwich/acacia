use acacia_editor::{
    presentation::timeline::TimelinePoint,
    state::{EditorPanelSnapshot, TimelinePanelView},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::{
    collection_elements::CollectionElements,
    elements::Elements,
    panels::{SHELL_PANELS, ShellPanel, ShellPanelProvider},
};
use acacia_ui::script::{UiActionEvent, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPointerButton};
use acacia_ui_controls::TimeSpanDrag;
use acacia_window::{WindowId, WindowInputFrames};

use crate::session::{TimelineGestures, TimelineKeys, TimelineScrub};

mod details;
mod presentation;
mod tween;

const GUTTER: f32 = 186.0;

#[derive(Clone, Copy, PartialEq)]
enum CaptureKind {
    Scrub,
    Span,
    Point,
}

#[derive(Clone)]
struct Capture {
    source: UiElementId,
    window: u64,
    context: String,
    kind: CaptureKind,
}

#[derive(Clone, Default)]
pub struct Timeline {
    document: Option<(acacia_ui_api::UiDocumentInstanceId, u32)>,
    items: CollectionElements,
    bounds: [f32; 4],
    context: String,
    capture: Option<Capture>,
    tween: tween::TweenControls,
    access: Vec<(UiElementId, bool)>,
    details: details::Details,
    /// What the viewport last showed of an open preview.
    shown: Option<(f32, TimelinePanelView)>,
}

impl Timeline {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    pub fn cancel(&mut self, session: &SessionHandle) -> Result<(), String> {
        self.details.cancel();
        self.tween.cancel(session)?;
        let Some(capture) = self.capture.take() else {
            return Ok(());
        };
        self.access.push((capture.source, false));
        match capture.kind {
            CaptureKind::Scrub => {
                session.with_session(|session| session.stop_timeline_preview());
                self.shown = None;
                return finish_scrub(session);
            }
            CaptureKind::Span => {
                session.with_session(|session| session.cancel_timeline_drag());
            }
            CaptureKind::Point => {
                session.with_session(|session| session.cancel_timeline_point_drag());
            }
        }
        Ok(())
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        visible: bool,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let bounds = elements
            .get("timeline-ruler")
            .and_then(|element| snapshot.element(element))
            .filter(|element| visible && element.visible.get())
            .and_then(|element| element.rect.get())
            .map(|rect| [rect.x, rect.y, rect.width.get(), rect.height.get()])
            .unwrap_or_default();
        let changed = self.bounds != bounds;
        self.bounds = bounds;
        let cancelled = self.capture.as_ref().is_some_and(|capture| {
            changed
                || snapshot
                    .element(capture.source)
                    .is_none_or(|element| !element.visible.get())
                || session.read().snapshot.timeline_selection.context != capture.context
                // The drag outlives its window's focus, as Slint's press does:
                // the platform still reports the release to this window.
                || frames.get(WindowId(capture.window)).is_none_or(|frame| {
                    frame
                        .key_transitions()
                        .iter()
                        .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
                })
        });
        let result = if cancelled
            || (self.tween.is_previewing()
                && (!visible || self.context != session.read().snapshot.timeline_selection.context))
        {
            Some(self.cancel(session))
        } else {
            changed.then_some(Ok(()))
        };
        match self.follow_preview(visible, session) {
            Ok(()) => result,
            Err(error) => Some(Err(error)),
        }
    }

    /// Keep the viewport on the open preview, whose subject may have changed
    /// under it, and end a preview the panel has left. The viewport goes back to
    /// the authored scene when the preview is gone, however it ended.
    fn follow_preview(&mut self, visible: bool, session: &SessionHandle) -> Result<(), String> {
        let published = session.read();
        let snapshot = &published.snapshot;
        let followed = snapshot.timeline_preview.as_ref().and_then(|preview| {
            let view = snapshot.timeline_panel.as_ref();
            match view.filter(|view| visible && view.asset_id == preview.asset_id) {
                Some(view) => Some((preview.time, view)),
                None => {
                    session.with_session(|session| session.stop_timeline_preview());
                    None
                }
            }
        });
        let Some((time, view)) = followed else {
            return match self.shown.take() {
                Some(_) => finish_scrub(session),
                None => Ok(()),
            };
        };
        let current = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.0 == time && shown.1 == *view);
        if !current {
            self.shown = Some((time, view.clone()));
            session.with_services(move |services| {
                services
                    .render()
                    .preview_timeline_at(&services.session().borrow(), time);
            });
        }
        Ok(())
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if !id.starts_with("timeline-") {
            return None;
        }
        if matches!(
            event.what(),
            (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            // Rows come and go with the selection. Only losing what holds the
            // pointer ends a gesture.
            let held = self
                .capture
                .as_ref()
                .is_some_and(|capture| capture.source == event.source());
            if held {
                return Some(self.cancel(session));
            }
            self.details.forget(event);
            return Some(Ok(()));
        }
        let snapshot = session.read().snapshot;
        if self.bounds[2] <= 0.0 || self.context != snapshot.timeline_selection.context {
            return Some(self.cancel(session));
        }
        if let Some(result) = self.details.handle(event, session) {
            return Some(result);
        }
        if let Some(result) = self.tween.handle(event, session) {
            return Some(result);
        }
        if event.what() == (UiEventId::Command, UiEventPhase::End) {
            let result = match id {
                "timeline-add-track" => {
                    let type_name = self.details.track_type().to_owned();
                    session.command(move |session| session.timeline_add_track_of_type(&type_name))
                }
                "timeline-remove-track" => {
                    session.command(|session| session.timeline_remove_selected_track())
                }
                "timeline-add-clip" => session.command(|session| session.timeline_append_clip()),
                "timeline-remove-clip" => {
                    session.command(|session| session.timeline_remove_selected_clip())
                }
                "timeline-add-key" => {
                    session.command(|session| session.timeline_add_key_at_playhead(""))
                }
                "timeline-add-marker" => {
                    session.command(|session| session.timeline_add_marker_at_playhead())
                }
                "timeline-remove-marker" => {
                    session.command(|session| session.timeline_remove_selected_marker())
                }
                "timeline-preview-stop" => {
                    session.with_session(|session| session.stop_timeline_preview());
                    return Some(Ok(()));
                }
                "timeline-track-select" => {
                    let track = event.item_text_key()?.to_owned();
                    // A tween's track is a composition parent: choosing it always
                    // clears the clip, so the next clip goes inside that parent.
                    let tween = snapshot
                        .timeline_panel
                        .as_ref()
                        .is_some_and(|view| view.is_tween);
                    session.with_session(move |session| {
                        if tween {
                            session.select_timeline_clip(&track, "")
                        } else {
                            session.select_timeline_track(&track)
                        }
                    });
                    return Some(Ok(()));
                }
                _ => return None,
            }?;
            return Some(acacia_editor_ui::actions::result(result));
        }
        let UiActionPayloadData::Pointer(pointer) = event.payload()? else {
            return None;
        };
        if event.what() == (UiEventId::Press, UiEventPhase::Start)
            && pointer.button == UiPointerButton::Primary
        {
            let Some(view) = snapshot.timeline_panel.as_ref() else {
                return Some(Ok(()));
            };
            let anchor = pointer.window_x;
            let scale = self.scale(&snapshot);
            let kind = match id {
                "timeline-scrub" => {
                    if !view.playback_enabled || snapshot.play_session_state.is_active() {
                        return Some(Ok(()));
                    }
                    CaptureKind::Scrub
                }
                "timeline-key-mark" => {
                    let selection = &snapshot.timeline_selection;
                    let point = TimelinePoint::Key {
                        track: selection.track.clone(),
                        clip: selection.clip.clone(),
                        index: event.item_text_key()?.parse().ok()?,
                    };
                    session.with_session(move |session| {
                        session.begin_timeline_point_drag(point, anchor, scale)
                    })?;
                    CaptureKind::Point
                }
                "timeline-marker-mark" => {
                    let point = TimelinePoint::Marker {
                        id: event.item_text_key()?.to_owned(),
                    };
                    session.with_session(move |session| {
                        session.begin_timeline_point_drag(point, anchor, scale)
                    })?;
                    CaptureKind::Point
                }
                _ => {
                    let mode = match id {
                        "timeline-clip-body" => TimeSpanDrag::Move,
                        "timeline-clip-start" if !view.is_tween => TimeSpanDrag::TrimStart,
                        "timeline-clip-end" if !view.is_tween => TimeSpanDrag::TrimEnd,
                        _ => return None,
                    };
                    let key = event.item_text_key()?;
                    let clip = view
                        .clips
                        .iter()
                        .find(|clip| clip_key(&clip.track_id, &clip.id) == key)?;
                    // As Slint's clip TouchArea does, a press on a clip that cannot
                    // move still selects it; the session starts no drag for it.
                    let track = clip.track_id.clone();
                    let clip = clip.id.clone();
                    session.with_session(move |session| {
                        session.begin_timeline_drag(&track, &clip, mode, anchor, scale)
                    })?;
                    CaptureKind::Span
                }
            };
            self.capture = Some(Capture {
                source: event.source(),
                window: event.window(),
                context: snapshot.timeline_selection.context.clone(),
                kind,
            });
            self.access.push((event.source(), true));
            if kind == CaptureKind::Scrub
                && let Err(error) = self.scrub(session, &snapshot, pointer.window_x)
            {
                let _ = self.cancel(session);
                return Some(Err(error));
            }
            return Some(Ok(()));
        }
        let capture = self.capture.as_ref()?;
        if capture.source != event.source() || capture.window != event.window() {
            return None;
        }
        match event.what() {
            (UiEventId::Hover, UiEventPhase::Update) => {
                let x = pointer.window_x;
                match capture.kind {
                    CaptureKind::Scrub => {
                        if let Err(error) = self.scrub(session, &snapshot, x) {
                            let _ = self.cancel(session);
                            return Some(Err(error));
                        }
                    }
                    CaptureKind::Span => {
                        session.with_session(move |session| session.update_timeline_drag(x))?;
                    }
                    CaptureKind::Point => {
                        session
                            .with_session(move |session| session.update_timeline_point_drag(x))?;
                    }
                }
                Some(Ok(()))
            }
            (UiEventId::Press, UiEventPhase::End) if pointer.button == UiPointerButton::Primary => {
                let capture = self.capture.take().unwrap();
                self.access.push((capture.source, false));
                let result = match capture.kind {
                    // The pose holds until the preview is stopped.
                    CaptureKind::Scrub => return Some(Ok(())),
                    CaptureKind::Span => {
                        session.command(|session| session.commit_timeline_drag())?
                    }
                    CaptureKind::Point => {
                        session.command(|session| session.commit_timeline_point_drag())?
                    }
                };
                Some(acacia_editor_ui::actions::result(result))
            }
            _ => None,
        }
    }

    fn scale(&self, snapshot: &EditorPanelSnapshot) -> f32 {
        let duration = snapshot
            .timeline_panel
            .as_ref()
            .map_or(1.0, |view| view.duration.max(1.0));
        (self.bounds[2] - GUTTER - 10.0).max(1.0) / duration
    }

    fn scrub(
        &self,
        session: &SessionHandle,
        snapshot: &EditorPanelSnapshot,
        x: f32,
    ) -> Result<(), String> {
        let time = (x - self.bounds[0] - GUTTER) / self.scale(snapshot);
        let Some(selection) = session.with_session(move |session| session.scrub_timeline(time))
        else {
            return Err("The editor services are unavailable.".into());
        };
        if let Some(view) = snapshot
            .timeline_panel
            .as_ref()
            .filter(|view| view.is_tween)
        {
            return tween::sample(session, &view.revision, f64::from(selection.playhead));
        }
        Ok(())
    }
}

fn finish_scrub(session: &SessionHandle) -> Result<(), String> {
    let error = session
        .with_services(|services| {
            if services.render().end_tween_preview() {
                return None;
            }
            services
                .render()
                .finish_timeline_scrub(&services.session().borrow())
                .restore_error
        })
        .flatten();
    error.map_or(Ok(()), Err)
}

fn clip_key(track: &str, clip: &str) -> String {
    format!("{}:{track}{clip}", track.len())
}

#[linkme::distributed_slice(SHELL_PANELS)]
static TIMELINE_PANEL: ShellPanelProvider = ShellPanelProvider {
    package: "acacia-timeline",
    create: || Box::new(Timeline::default()),
};

impl ShellPanel for Timeline {
    fn clone_panel(&self) -> Box<dyn ShellPanel> {
        Box::new(self.clone())
    }

    fn dock_panel(&self) -> &'static str {
        "timeline"
    }

    fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        Timeline::poll(self, snapshot)
    }

    fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        visible: bool,
        session: &SessionHandle,
        _now: f64,
    ) -> Option<Result<(), String>> {
        Timeline::observe(self, snapshot, frames, elements, visible, session)
    }

    /// A timeline gesture's end changes nothing the shell shows.
    fn cancel(&mut self, session: &SessionHandle) -> Result<bool, String> {
        Timeline::cancel(self, session).map(|()| false)
    }

    fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        Timeline::handle(self, event, session)
    }

    fn publish(
        &mut self,
        commands: &mut acacia_ui::script::UiPresentationCommands,
        document: acacia_ui_api::UiDocumentInstanceId,
        generation: u32,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
        collections: &mut acacia_ui::script::UiCollectionRows,
    ) {
        Timeline::publish(
            self,
            commands,
            document,
            generation,
            snapshot,
            elements,
            collections,
        );
    }
}
