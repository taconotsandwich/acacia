use crate::state::{EditorPanelSnapshot, TimelineClipView, TimelinePanelView};
use acacia_ui_controls::{drag_time_span, TimeSpan, TimeSpanDrag};
use std::cell::RefCell;

#[derive(Debug, Default)]
pub struct TimelineView {
    state: RefCell<TimelineViewState>,
}

#[derive(Debug, Default)]
struct TimelineViewState {
    context: String,
    track: String,
    clip: String,
    playhead: f32,
    drag: Option<TimelineDragState>,
}

#[derive(Debug)]
struct TimelineDragState {
    track: String,
    clip: String,
    origin: TimeSpan,
    current: TimeSpan,
    mode: TimeSpanDrag,
    anchor: f32,
    scale: f32,
    active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelineDragPreview {
    pub track: String,
    pub clip: String,
    pub range: TimeSpan,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimelineSelection {
    pub context: String,
    pub track: String,
    pub clip: String,
    pub playhead: f32,
    pub drag: Option<TimelineDragPreview>,
    pub can_add_clip: bool,
    pub can_remove_clip: bool,
}

#[cfg(any(feature = "editor-package-acacia-timeline", test))]
pub(crate) struct TimelineDragCommit {
    pub asset: String,
    pub track: String,
    pub clip: String,
    pub range: TimeSpan,
    pub mode: TimeSpanDrag,
}

impl TimelineView {
    pub fn clear(&self) {
        *self.state.borrow_mut() = TimelineViewState::default();
    }

    pub fn project(&self, snapshot: &EditorPanelSnapshot) -> TimelineSelection {
        let Some(view) = snapshot.timeline_panel.as_ref() else {
            self.clear();
            return TimelineSelection::default();
        };
        let context = serde_json::to_string(&(
            &snapshot.project_path,
            &snapshot.world_document_path,
            &snapshot.selected_node_id,
            &view.asset_id,
            view.editable,
            view.playback_enabled,
        ))
        .expect("timeline context contains serializable values");
        let mut state = self.state.borrow_mut();
        if state.context != context {
            *state = TimelineViewState {
                context: context.clone(),
                ..TimelineViewState::default()
            };
        }
        if !view.tracks.iter().any(|track| track.id == state.track) {
            state.track = view
                .tracks
                .first()
                .map_or(String::new(), |track| track.id.clone());
        }
        if !view
            .clips
            .iter()
            .any(|clip| clip.id == state.clip && clip.track_id == state.track)
        {
            state.clip.clear();
        }
        if state.drag.as_ref().is_some_and(|drag| {
            !editable_track(view, &drag.track)
                || !view.clips.iter().any(|clip| {
                    clip.id == drag.clip
                        && clip.track_id == drag.track
                        && clip_range(clip) == drag.origin
                })
        }) {
            state.drag = None;
        }
        state.playhead = if state.playhead.is_finite() && view.duration.is_finite() {
            state.playhead.clamp(0.0, view.duration.max(0.0))
        } else {
            0.0
        };
        TimelineSelection {
            context,
            track: state.track.clone(),
            clip: state.clip.clone(),
            playhead: state.playhead,
            drag: state
                .drag
                .as_ref()
                .filter(|drag| drag.active)
                .map(|drag| TimelineDragPreview {
                    track: drag.track.clone(),
                    clip: drag.clip.clone(),
                    range: drag.current,
                }),
            can_add_clip: editable_track(view, &state.track),
            can_remove_clip: editable_track(view, &state.track) && !state.clip.is_empty(),
        }
    }

    pub fn select(
        &self,
        snapshot: &EditorPanelSnapshot,
        track: &str,
        clip: &str,
    ) -> TimelineSelection {
        self.project(snapshot);
        if let Some(view) = snapshot.timeline_panel.as_ref() {
            if view.tracks.iter().any(|row| row.id == track)
                && (clip.is_empty()
                    || view
                        .clips
                        .iter()
                        .any(|row| row.track_id == track && row.id == clip))
            {
                let mut state = self.state.borrow_mut();
                if state.track != track || state.clip != clip {
                    state.drag = None;
                }
                state.track = track.into();
                state.clip = clip.into();
            }
        }
        self.project(snapshot)
    }

    pub fn scrub(&self, snapshot: &EditorPanelSnapshot, time: f32) -> TimelineSelection {
        self.project(snapshot);
        if time.is_finite()
            && snapshot
                .timeline_panel
                .as_ref()
                .is_some_and(|view| view.playback_enabled)
        {
            self.state.borrow_mut().playhead = time;
        }
        self.project(snapshot)
    }

    pub fn begin_drag(
        &self,
        snapshot: &EditorPanelSnapshot,
        track: &str,
        clip: &str,
        mode: TimeSpanDrag,
        anchor: f32,
        scale: f32,
    ) -> TimelineSelection {
        self.select(snapshot, track, clip);
        self.state.borrow_mut().drag = None;
        if anchor.is_finite() && scale.is_finite() && scale > 0.0 {
            if let Some(view) = snapshot
                .timeline_panel
                .as_ref()
                .filter(|view| editable_track(view, track))
            {
                if let Some(clip) = view
                    .clips
                    .iter()
                    .find(|row| row.track_id == track && row.id == clip)
                {
                    let range = clip_range(clip);
                    if drag_time_span(range, 0.0, 0.05, mode).is_some() {
                        self.state.borrow_mut().drag = Some(TimelineDragState {
                            track: track.into(),
                            clip: clip.id.clone(),
                            origin: range,
                            current: range,
                            mode,
                            anchor,
                            scale,
                            active: false,
                        });
                    }
                }
            }
        }
        self.project(snapshot)
    }

    pub fn update_drag(&self, snapshot: &EditorPanelSnapshot, pointer: f32) -> TimelineSelection {
        self.project(snapshot);
        if pointer.is_finite() {
            if let Some(drag) = self.state.borrow_mut().drag.as_mut() {
                let pixels = f64::from(pointer) - f64::from(drag.anchor);
                if drag.mode != TimeSpanDrag::Move || pixels.abs() > 3.0 {
                    drag.active = true;
                }
                if drag.active {
                    if let Some(range) =
                        drag_time_span(drag.origin, pixels / f64::from(drag.scale), 0.05, drag.mode)
                    {
                        drag.current = range;
                    }
                }
            }
        }
        self.project(snapshot)
    }

    pub fn cancel_drag(&self, snapshot: &EditorPanelSnapshot) -> TimelineSelection {
        self.state.borrow_mut().drag = None;
        self.project(snapshot)
    }

    #[cfg(any(feature = "editor-package-acacia-timeline", test))]
    pub(crate) fn finish_drag(&self, snapshot: &EditorPanelSnapshot) -> Option<TimelineDragCommit> {
        self.project(snapshot);
        let drag = self.state.borrow_mut().drag.take()?;
        if !drag.active || drag.current == drag.origin {
            return None;
        }
        Some(TimelineDragCommit {
            asset: snapshot.timeline_panel.as_ref()?.asset_id.clone(),
            track: drag.track,
            clip: drag.clip,
            range: drag.current,
            mode: drag.mode,
        })
    }
}

pub(crate) fn editable_track(view: &TimelinePanelView, id: &str) -> bool {
    view.editable
        && view
            .tracks
            .iter()
            .any(|track| track.id == id && !track.locked)
}

fn clip_range(clip: &TimelineClipView) -> TimeSpan {
    TimeSpan {
        start: f64::from(clip.start),
        duration: f64::from(clip.duration),
    }
}

#[cfg(test)]
#[path = "../tests/presentation/timeline.rs"]
mod tests;
