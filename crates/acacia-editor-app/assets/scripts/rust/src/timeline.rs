use acacia_editor::state::{EditorPanelSnapshot, TimelinePanelView};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPointerButton};
use acacia_ui_controls::TimeSpanDrag;
use acacia_window::{WindowId, WindowInputFrames};

use crate::{collection_elements::CollectionElements, combo::ComboList, elements::Elements};

mod presentation;

const GUTTER: f32 = 186.0;

#[derive(Clone)]
struct Capture {
    source: UiElementId,
    window: u64,
    context: String,
    scrub: bool,
}

#[derive(Clone, Default)]
pub struct Timeline {
    document: Option<(acacia_ui_api::UiDocumentInstanceId, u32)>,
    items: CollectionElements,
    bounds: [f32; 4],
    context: String,
    capture: Option<Capture>,
    access: Vec<(UiElementId, bool)>,
    list: ComboList,
    track_type: String,
}

impl Timeline {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    pub fn cancel(&mut self, session: &SessionHandle) -> Result<(), String> {
        let Some(capture) = self.capture.take() else {
            return Ok(());
        };
        self.access.push((capture.source, false));
        if capture.scrub {
            finish_scrub(session)
        } else {
            session.with_session(|session| session.cancel_timeline_drag());
            Ok(())
        }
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
        if cancelled {
            Some(self.cancel(session))
        } else {
            changed.then_some(Ok(()))
        }
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if !event.authored_id().starts_with("timeline-") {
            return None;
        }
        if matches!(
            event.what(),
            (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            return Some(self.cancel(session));
        }
        match (event.authored_id(), event.what()) {
            ("timeline-track-type", (UiEventId::Command, UiEventPhase::End)) => {
                self.list.ask(event, None);
                return Some(Ok(()));
            }
            ("timeline-track-type-popup", (UiEventId::Popup, UiEventPhase::End)) => {
                self.list.close();
                return Some(Ok(()));
            }
            ("timeline-track-type-option", (UiEventId::Command, UiEventPhase::End)) => {
                self.list.close();
                if let Some(key) = event.item_text_key() {
                    self.track_type = key.to_owned();
                }
                return Some(Ok(()));
            }
            _ => {}
        }
        let snapshot = session.read().snapshot;
        if self.bounds[2] <= 0.0 || self.context != snapshot.timeline_selection.context {
            return Some(self.cancel(session));
        }
        if event.what() == (UiEventId::Command, UiEventPhase::End) {
            let result = match event.authored_id() {
                "timeline-add-track" => {
                    let picked = snapshot
                        .timeline_panel
                        .as_ref()
                        .map_or(String::new(), |view| self.picked_type(view).to_owned());
                    session.command(move |session| session.timeline_add_track_of_type(&picked))
                }
                "timeline-add-clip" => session.command(|session| session.timeline_append_clip()),
                "timeline-remove-clip" => {
                    session.command(|session| session.timeline_remove_selected_clip())
                }
                _ => return None,
            }?;
            return Some(crate::actions::result(result));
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
            let scrub = event.authored_id() == "timeline-scrub";
            if scrub {
                if !view.playback_enabled || snapshot.play_session_state.is_active() {
                    return Some(Ok(()));
                }
            } else {
                let mode = match event.authored_id() {
                    "timeline-clip-body" => TimeSpanDrag::Move,
                    "timeline-clip-start" => TimeSpanDrag::TrimStart,
                    "timeline-clip-end" => TimeSpanDrag::TrimEnd,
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
                let anchor = pointer.window_x;
                let scale = self.scale(&snapshot);
                session.with_session(move |session| {
                    session.begin_timeline_drag(&track, &clip, mode, anchor, scale)
                })?;
            }
            self.capture = Some(Capture {
                source: event.source(),
                window: event.window(),
                context: snapshot.timeline_selection.context.clone(),
                scrub,
            });
            self.access.push((event.source(), true));
            if scrub {
                self.scrub(session, &snapshot, pointer.window_x);
            }
            return Some(Ok(()));
        }
        let capture = self.capture.as_ref()?;
        if capture.source != event.source() || capture.window != event.window() {
            return None;
        }
        match event.what() {
            (UiEventId::Hover, UiEventPhase::Update) => {
                if capture.scrub {
                    self.scrub(session, &snapshot, pointer.window_x);
                } else {
                    let x = pointer.window_x;
                    session.with_session(move |session| session.update_timeline_drag(x))?;
                }
                Some(Ok(()))
            }
            (UiEventId::Press, UiEventPhase::End) if pointer.button == UiPointerButton::Primary => {
                let capture = self.capture.take().unwrap();
                self.access.push((capture.source, false));
                Some(if capture.scrub {
                    finish_scrub(session)
                } else {
                    crate::actions::result(
                        session.command(|session| session.commit_timeline_drag())?,
                    )
                })
            }
            _ => None,
        }
    }

    /// The type `+ Track` adds: the one picked while it is still on offer, or
    /// else the first the timeline offers.
    fn picked_type<'a>(&'a self, view: &'a TimelinePanelView) -> &'a str {
        view.track_types
            .iter()
            .find(|offered| **offered == self.track_type)
            .or(view.track_types.first())
            .map_or("", String::as_str)
    }

    fn scale(&self, snapshot: &EditorPanelSnapshot) -> f32 {
        let duration = snapshot
            .timeline_panel
            .as_ref()
            .map_or(1.0, |view| view.duration.max(1.0));
        (self.bounds[2] - GUTTER - 10.0).max(1.0) / duration
    }

    fn scrub(&self, session: &SessionHandle, snapshot: &EditorPanelSnapshot, x: f32) {
        let time = (x - self.bounds[0] - GUTTER) / self.scale(snapshot);
        let Some(selection) = session.with_session(move |session| session.scrub_timeline(time))
        else {
            return;
        };
        session.with_services(move |services| {
            services
                .render()
                .preview_timeline_at(&services.session().borrow(), selection.playhead);
        });
    }
}

fn finish_scrub(session: &SessionHandle) -> Result<(), String> {
    let error = session
        .with_services(|services| {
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
