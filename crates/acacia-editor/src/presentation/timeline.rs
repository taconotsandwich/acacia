use crate::state::{EditorPanelSnapshot, TimelineClipView, TimelinePanelView};
use acacia_ui_controls::{TimeSpan, TimeSpanDrag, drag_time_span};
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
    /// In the selected clip's keys.
    key: Option<usize>,
    marker: String,
    point: Option<TimelinePointDrag>,
}

/// A thing with one time: a key of a clip, or a marker on the ruler.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelinePoint {
    Key {
        track: String,
        clip: String,
        index: usize,
    },
    Marker {
        id: String,
    },
}

#[derive(Debug)]
struct TimelinePointDrag {
    point: TimelinePoint,
    origin: f64,
    current: f64,
    anchor: f32,
    scale: f32,
    active: bool,
}

/// Where a point being dragged shows, in its own time.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelinePointPreview {
    pub point: TimelinePoint,
    pub time: f64,
}

#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) struct TimelinePointCommit {
    pub asset: String,
    pub point: TimelinePoint,
    pub time: f64,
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
    revision: String,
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
    pub can_remove_track: bool,
    pub key: Option<usize>,
    pub marker: String,
    pub point: Option<TimelinePointPreview>,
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
        let keys = selected_clip(view, &state.track, &state.clip).map_or(0, |clip| clip.keys.len());
        if state.key.is_some_and(|key| key >= keys) {
            state.key = None;
        }
        if !view.markers.iter().any(|marker| marker.id == state.marker) {
            state.marker.clear();
        }
        if state.point.as_ref().is_some_and(|drag| {
            point_editable(view, &drag.point).is_none_or(|(origin, _, _)| origin != drag.origin)
        }) {
            state.point = None;
        }
        if state.drag.as_ref().is_some_and(|drag| {
            drag.revision != view.revision
                || !editable_track(view, &drag.track)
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
            context: serde_json::to_string(&(&context, &view.revision)).expect("timeline revision"),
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
            can_remove_track: editable_track(view, &state.track),
            key: state.key,
            marker: state.marker.clone(),
            point: state.point.as_ref().filter(|drag| drag.active).map(|drag| {
                TimelinePointPreview {
                    point: drag.point.clone(),
                    time: drag.current,
                }
            }),
        }
    }

    pub fn select(
        &self,
        snapshot: &EditorPanelSnapshot,
        track: &str,
        clip: &str,
    ) -> TimelineSelection {
        self.project(snapshot);
        if let Some(view) = snapshot.timeline_panel.as_ref()
            && view.tracks.iter().any(|row| row.id == track)
            && (clip.is_empty()
                || view
                    .clips
                    .iter()
                    .any(|row| row.track_id == track && row.id == clip))
        {
            let mut state = self.state.borrow_mut();
            if state.track != track || state.clip != clip {
                state.drag = None;
                state.point = None;
                state.key = None;
            }
            state.marker.clear();
            state.track = track.into();
            state.clip = clip.into();
        }
        self.project(snapshot)
    }

    pub fn select_key(&self, snapshot: &EditorPanelSnapshot, index: usize) -> TimelineSelection {
        self.project(snapshot);
        self.state.borrow_mut().key = Some(index);
        self.project(snapshot)
    }

    pub fn select_marker(&self, snapshot: &EditorPanelSnapshot, marker: &str) -> TimelineSelection {
        self.project(snapshot);
        self.state.borrow_mut().marker = marker.into();
        self.project(snapshot)
    }

    pub fn begin_point(
        &self,
        snapshot: &EditorPanelSnapshot,
        point: TimelinePoint,
        anchor: f32,
        scale: f32,
    ) -> TimelineSelection {
        match &point {
            TimelinePoint::Key { track, clip, index } => {
                self.select(snapshot, track, clip);
                self.select_key(snapshot, *index);
            }
            TimelinePoint::Marker { id } => {
                self.select_marker(snapshot, id);
            }
        }
        let origin = snapshot
            .timeline_panel
            .as_ref()
            .and_then(|view| point_editable(view, &point));
        let mut state = self.state.borrow_mut();
        state.point = None;
        if let Some((origin, _, _)) =
            origin.filter(|_| anchor.is_finite() && scale.is_finite() && scale > 0.0)
        {
            state.point = Some(TimelinePointDrag {
                point,
                origin,
                current: origin,
                anchor,
                scale,
                active: false,
            });
        }
        drop(state);
        self.project(snapshot)
    }

    pub fn update_point(&self, snapshot: &EditorPanelSnapshot, pointer: f32) -> TimelineSelection {
        self.project(snapshot);
        if let (true, Some(view)) = (pointer.is_finite(), snapshot.timeline_panel.as_ref())
            && let Some(drag) = self.state.borrow_mut().point.as_mut()
        {
            let pixels = f64::from(pointer) - f64::from(drag.anchor);
            drag.active |= pixels.abs() > 3.0;
            if let (true, Some((_, limit, rate))) = (drag.active, point_editable(view, &drag.point))
            {
                let moved = drag.origin + pixels / f64::from(drag.scale) * rate;
                drag.current = moved.clamp(0.0, limit);
            }
        }
        self.project(snapshot)
    }

    pub fn cancel_point(&self, snapshot: &EditorPanelSnapshot) -> TimelineSelection {
        self.state.borrow_mut().point = None;
        self.project(snapshot)
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub(crate) fn finish_point(
        &self,
        snapshot: &EditorPanelSnapshot,
    ) -> Option<TimelinePointCommit> {
        self.project(snapshot);
        let drag = self.state.borrow_mut().point.take()?;
        if !drag.active || drag.current == drag.origin {
            return None;
        }
        Some(TimelinePointCommit {
            asset: snapshot.timeline_panel.as_ref()?.asset_id.clone(),
            point: drag.point,
            time: drag.current,
        })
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
        if anchor.is_finite()
            && scale.is_finite()
            && scale > 0.0
            && let Some(view) = snapshot.timeline_panel.as_ref().filter(|view| {
                editable_track(view, track) && (!view.is_tween || mode == TimeSpanDrag::Move)
            })
            && let Some(clip) = view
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
                    revision: view.revision.clone(),
                });
            }
        }
        self.project(snapshot)
    }

    pub fn update_drag(&self, snapshot: &EditorPanelSnapshot, pointer: f32) -> TimelineSelection {
        self.project(snapshot);
        if pointer.is_finite()
            && let Some(drag) = self.state.borrow_mut().drag.as_mut()
        {
            let pixels = f64::from(pointer) - f64::from(drag.anchor);
            if drag.mode != TimeSpanDrag::Move || pixels.abs() > 3.0 {
                drag.active = true;
            }
            if drag.active
                && let Some(range) =
                    drag_time_span(drag.origin, pixels / f64::from(drag.scale), 0.05, drag.mode)
            {
                drag.current = range;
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

fn selected_clip<'a>(
    view: &'a TimelinePanelView,
    track: &str,
    clip: &str,
) -> Option<&'a TimelineClipView> {
    view.clips
        .iter()
        .find(|row| row.track_id == track && row.id == clip)
}

/// A point's time, the most it can reach, and how much of its time a second on
/// the ruler is, if it can be edited now.
fn point_editable(view: &TimelinePanelView, point: &TimelinePoint) -> Option<(f64, f64, f64)> {
    match point {
        TimelinePoint::Key { track, clip, index } => {
            let clip = selected_clip(view, track, clip).filter(|_| editable_track(view, track))?;
            let key = clip.keys.get(*index)?;
            Some((key.time, clip.duration * clip.speed, clip.speed))
        }
        TimelinePoint::Marker { id } => {
            let marker = view.markers.iter().find(|marker| marker.id == *id);
            let marker = marker.filter(|_| view.editable)?;
            Some((marker.time, f64::from(view.duration).max(0.0), 1.0))
        }
    }
}

fn clip_range(clip: &TimelineClipView) -> TimeSpan {
    TimeSpan {
        start: clip.start,
        duration: clip.duration,
    }
}

#[cfg(test)]
#[path = "../tests/presentation/timeline.rs"]
mod tests;
