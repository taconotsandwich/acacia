use crate::state::{AnimationKeyView, AnimationPanelView, EditorPanelSnapshot};
use std::cell::RefCell;

#[derive(Debug, Default)]
pub struct AnimationView {
    state: RefCell<AnimationViewState>,
}

#[derive(Debug, Default)]
struct AnimationViewState {
    context: String,
    selected: Option<usize>,
    playhead: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimationSelection {
    pub context: String,
    pub sample_rate_stamp: String,
    pub duration_stamp: String,
    /// Names the clip-wide fields an edit was made against.
    pub clip_stamp: String,
    pub playhead: f32,
    pub selected: Option<AnimationKeyView>,
    pub sample_rate_editable: bool,
    pub key_duration_editable: bool,
    /// Whether the selected key's time, value and neighbours can be edited: a
    /// key of a curve in a clip document the project owns.
    pub keys_editable: bool,
    /// How the selected key's curve runs between keys.
    pub interpolation: String,
    /// Whether the clip's frame list, repeat count and direction can be edited.
    pub clip_editable: bool,
}

pub fn animation_keys(view: &AnimationPanelView) -> impl Iterator<Item = AnimationKeyView> + '_ {
    view.lanes
        .iter()
        .flat_map(|lane| lane.keys.iter().map(move |key| (lane.index, key)))
        .enumerate()
        .map(|(index, (lane_index, key))| AnimationKeyView {
            index,
            lane_index,
            ..key.clone()
        })
}

impl AnimationView {
    pub fn clear(&self) {
        *self.state.borrow_mut() = AnimationViewState::default();
    }

    pub fn select(&self, snapshot: &EditorPanelSnapshot, index: usize) -> AnimationSelection {
        self.project(snapshot);
        if let Some(key) = snapshot
            .animation_panel
            .as_ref()
            .and_then(|view| animation_keys(view).find(|key| key.index == index))
        {
            let mut state = self.state.borrow_mut();
            state.selected = Some(index);
            state.playhead = key.time;
        }
        self.project(snapshot)
    }

    pub fn scrub(&self, snapshot: &EditorPanelSnapshot, time: f32) -> AnimationSelection {
        self.project(snapshot);
        if time.is_finite() {
            self.state.borrow_mut().playhead = time;
        }
        self.project(snapshot)
    }

    /// Move the playhead without reconciling against a snapshot, for a clock
    /// that already knows its time is inside the clip.
    pub fn seek(&self, time: f32) {
        self.state.borrow_mut().playhead = time;
    }

    /// Reconcile selection once in the session, then publish owned values to all
    /// windows. A different document starts with its first key and time zero.
    pub fn project(&self, snapshot: &EditorPanelSnapshot) -> AnimationSelection {
        let Some(view) = snapshot.animation_panel.as_ref() else {
            self.clear();
            return AnimationSelection::default();
        };
        let context = serde_json::to_string(&(
            &snapshot.project_path,
            &snapshot.world_document_path,
            &snapshot.selected_node_id,
            &view.asset_id,
            &view.clip_kind,
            view.editable,
        ))
        .expect("animation context contains serializable values");
        let mut state = self.state.borrow_mut();
        if state.context != context {
            *state = AnimationViewState {
                context: context.clone(),
                ..AnimationViewState::default()
            };
        }
        let selected = animation_keys(view)
            .find(|key| Some(key.index) == state.selected)
            .or_else(|| animation_keys(view).next());
        state.selected = selected.as_ref().map(|key| key.index);
        state.playhead = if view.duration.is_finite() && state.playhead.is_finite() {
            state.playhead.clamp(0.0, view.duration.max(0.0))
        } else {
            0.0
        };
        let sample_rate_stamp = serde_json::to_string(&(&context, view.sample_rate))
            .expect("animation sample rate is serializable");
        let duration_stamp = selected
            .as_ref()
            .map(|key| {
                serde_json::to_string(&(
                    &context,
                    key.index,
                    key.lane_index,
                    key.time,
                    key.duration,
                    &key.source,
                    &key.value,
                ))
                .expect("animation key is serializable")
            })
            .unwrap_or_default();
        let keys_editable = view.editable
            && view.clip_kind == "acacia.animation3d.animationclip3d"
            && selected
                .as_ref()
                .is_some_and(|key| key.source.contains(".keyframes["));
        let interpolation = selected
            .as_ref()
            .and_then(|key| view.lanes.get(key.lane_index))
            .map_or_else(String::new, |lane| lane.interpolation.clone());
        let clip_stamp = serde_json::to_string(&(&context, &view.repeat_count, &view.direction))
            .expect("animation clip fields are serializable");
        let sprite_clip_editable =
            view.editable && view.clip_kind == "acacia.animation2d.spriteanimationclip";
        AnimationSelection {
            context,
            sample_rate_stamp,
            duration_stamp,
            clip_stamp,
            playhead: state.playhead,
            selected,
            keys_editable,
            interpolation,
            sample_rate_editable: view.editable
                && matches!(
                    view.clip_kind.as_str(),
                    "acacia.animation2d.spriteanimationclip" | "acacia.animation3d.animationclip3d"
                ),
            key_duration_editable: sprite_clip_editable && state.selected.is_some(),
            clip_editable: sprite_clip_editable,
        }
    }
}

#[cfg(test)]
#[path = "../tests/presentation/animation.rs"]
mod tests;
