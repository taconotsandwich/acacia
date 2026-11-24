use crate::state::{
    AssetEntry, EditorState, TimelineClipView, TimelinePanelView, TimelineTrackView,
};

use super::{
    super::paths::{
        open_project_dir_from_state, resolve_asset_source_file, source_path_from_registry_path,
    },
    EditorProjectError, TweenDocument,
    inspector::label,
    invalid,
};

pub(crate) fn selected_tween_view(state: &EditorState) -> Option<TimelinePanelView> {
    let (asset, document) = selected_document(state).ok()?;
    Some(view(asset, &document))
}

pub(super) fn selected_document(
    state: &EditorState,
) -> Result<(&AssetEntry, TweenDocument), EditorProjectError> {
    let asset = state
        .selected_asset()
        .ok_or_else(|| invalid("Select a tween asset"))?;
    let path = source_path_from_registry_path(&asset.path);
    if !path.ends_with(".tween.json") {
        return Err(invalid("Select a tween asset"));
    }
    let project_dir = open_project_dir_from_state(state)?;
    let file = resolve_asset_source_file(&project_dir, &path)?
        .ok_or_else(|| invalid("Tween asset is missing"))?;
    let bytes = std::fs::read(file)?;
    Ok((asset, TweenDocument::read(&bytes)?))
}

pub(super) fn revision(asset: &AssetEntry, document: &TweenDocument) -> String {
    format!(
        "{}:{}",
        asset.id,
        acacia_asset::hash_bytes(&document.encode().expect("validated clip"))
    )
}

fn view(asset: &AssetEntry, document: &TweenDocument) -> TimelinePanelView {
    let durations = display_durations(document);
    let mut extent = if durations[0].is_finite() {
        durations[0].max(1.)
    } else {
        1.
    };
    let mut tracks = Vec::new();
    let mut clips = Vec::new();
    for (index, node) in document.nodes().iter().enumerate() {
        if node["kind"] == 3 {
            tracks.push(TimelineTrackView {
                id: label(index, node),
                name: label(index, node),
                type_name: "Parent-local time".into(),
                binding: String::new(),
                binding_label: "Edit bindings in Inspector".into(),
                muted: false,
                locked: false,
                clip_count: 0,
                fields: Vec::new(),
            });
        }
        if index > 0 {
            let start = node["at"].as_f64().expect("start");
            let duration = durations[index];
            extent = extent.max(start + if duration.is_finite() { duration } else { 1. });
        }
    }
    // A standalone clip can be composed directly, just like the public API.
    if tracks.is_empty() {
        tracks.push(TimelineTrackView {
            id: label(0, &document.nodes()[0]),
            name: "Root clip".into(),
            type_name: "Add a clip to form a sequence".into(),
            binding: String::new(),
            binding_label: String::new(),
            muted: false,
            locked: false,
            clip_count: 0,
            fields: Vec::new(),
        });
    }
    for (index, node) in document.nodes().iter().enumerate().skip(1) {
        let parent = node["parent"].as_u64().expect("parent") as usize;
        let parent_label = label(parent, &document.nodes()[parent]);
        let track = tracks
            .iter_mut()
            .find(|track| track.id == parent_label)
            .expect("sequence parent");
        track.clip_count += 1;
        let start = node["at"].as_f64().expect("start");
        clips.push(TimelineClipView {
            id: label(index, node),
            track_id: parent_label,
            start,
            duration: if durations[index].is_finite() {
                durations[index]
            } else {
                extent - start
            },
            // A tween lane holds no keys or timeline fields: its values and
            // settings are edited in the Inspector.
            fields: Vec::new(),
            keys: Vec::new(),
            curve: false,
            discrete: false,
            speed: 1.0,
            payload: Vec::new(),
        });
    }
    TimelinePanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        is_tween: true,
        revision: revision(asset, document),
        context_label: "Tween asset".into(),
        status_label:
            "Each lane uses its sequence's local seconds; values and settings are in Inspector"
                .into(),
        editable: true,
        playback_enabled: false,
        // New lanes come from the tween composition controls, not track types.
        track_types: Vec::new(),
        duration: finite_display_time(extent),
        tracks,
        clips,
        markers: Vec::new(),
    }
}

fn finite_display_time(time: f64) -> f32 {
    time.min(f64::from(f32::MAX) / 4.) as f32
}

/// Only determines rectangle widths in the authoring view. Playback and all
/// composition commands use native TweenClip; no values are sampled here.
fn display_durations(document: &TweenDocument) -> Vec<f64> {
    let mut lengths: Vec<_> = document
        .nodes()
        .iter()
        .map(|node| {
            if node["kind"] == 3 || node["kind"] == 2 {
                0.
            } else {
                node["duration"].as_f64().expect("duration")
            }
        })
        .collect();
    for (index, node) in document.nodes().iter().enumerate().rev() {
        let settings = &node["settings"];
        let cycles = settings["cycles"].as_u64().expect("cycles");
        let scale = settings["time_scale"].as_f64().expect("scale");
        lengths[index] = if cycles == 0 || scale == 0. {
            f64::INFINITY
        } else {
            (settings["delay"].as_f64().expect("delay") + lengths[index] * cycles as f64) / scale
        };
        if index > 0 {
            let parent = node["parent"].as_u64().expect("parent") as usize;
            lengths[parent] =
                lengths[parent].max(node["at"].as_f64().expect("start") + lengths[index]);
        }
    }
    lengths
}

#[cfg(test)]
#[path = "../../tests/project/tween/view.rs"]
mod tests;
