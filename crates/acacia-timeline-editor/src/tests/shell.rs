use std::sync::Arc;

use super::*;
use acacia_ecs::World;
use acacia_editor::state::{EditorState, TimelineClipView, TimelineTrackView};
use acacia_events::EngineEventQueue;
use acacia_ui_api::{UICollectionFieldId, UICollectionId};
use acacia_ui_mount::engine::document_from_world;
use acacia_ui_mount::{MountedUIInstance, UIDocumentStore, presentation_collection};

const TIMELINE_CLIPS_MARKUP: &str = r#"<!DOCTYPE html>
<html>
<body>
  <template name="timeline-clip">
    <div id="timeline-clip" class="timeline-clip" acacia-item-key="$key"
         acacia-bind-class="$item.class" style="--left: 0; --top: 0; --w: 3"
         acacia-bind-style="--left: $item.left; --top: $item.top; --w: $item.width">
      <button id="timeline-clip-body" class="timeline-clip-body"
              acacia-bind-text="$item.label" acacia-focusable="false"></button>
      <button id="timeline-clip-start" class="timeline-clip-grip start"
              acacia-focusable="false" acacia-bind-hidden="!$item.trimmable"
              aria-label="Trim clip start"></button>
      <button id="timeline-clip-end" class="timeline-clip-grip end"
              acacia-focusable="false" acacia-bind-hidden="!$item.trimmable"
              aria-label="Trim clip end"></button>
    </div>
  </template>
  <div id="timeline-clips" acacia-items="timeline-clips" acacia-item-template="timeline-clip"></div>
</body>
</html>"#;

#[test]
fn publish_clamps_extreme_negative_clip_start_to_finite_pixels() {
    let mut world = World::new();
    acacia_ui_mount::register_ui_element_components(&mut world);
    world.insert_resource(EngineEventQueue::new());
    let canvas = world.spawn();
    let doc_asset = Arc::new(acacia_ui_mount::test_support::document(TIMELINE_CLIPS_MARKUP));
    let instance = MountedUIInstance::mount(&mut world, canvas, doc_asset, None);
    let mut store = UIDocumentStore::new();
    store.insert(canvas, instance);
    world.insert_resource(store);

    let mut timeline = Timeline::default();
    let mut collections = UICollectionRows::default();

    let mut snapshot = EditorState::default().snapshot();
    snapshot.timeline_panel = Some(TimelinePanelView {
        asset_id: "timeline-1".into(),
        asset_name: "Shot".into(),
        revision: "rev-1".into(),
        duration: 8.0,
        editable: true,
        playback_enabled: true,
        is_tween: false,
        status_label: String::new(),
        context_label: String::new(),
        track_types: Vec::new(),
        tracks: vec![TimelineTrackView {
            id: "t0".into(),
            name: "Track".into(),
            type_name: "Transform3DPosition".into(),
            binding: "Cube".into(),
            binding_label: "Cube".into(),
            muted: false,
            locked: false,
            clip_count: 1,
            fields: Vec::new(),
        }],
        clips: vec![TimelineClipView {
            id: "c0".into(),
            track_id: "t0".into(),
            start: -1.0e39,
            duration: 1.0,
            speed: 1.0,
            curve: false,
            discrete: false,
            keys: Vec::new(),
            fields: Vec::new(),
            payload: Vec::new(),
        }],
        markers: Vec::new(),
    });

    {
        let doc = document_from_world(&mut world, canvas);
        timeline.publish(&doc, 1, &snapshot, &mut collections);
    }

    let store = world.resource::<UIDocumentStore>();
    let instance = store.get(canvas).expect("mounted timeline document");
    let records = presentation_collection(instance, UICollectionId::from_name("timeline-clips"))
        .expect("timeline-clips collection");
    assert_eq!(records.len(), 1);
    let left = records[0]
        .field(UICollectionFieldId::from_name("left"))
        .and_then(|value| value.as_number())
        .expect("numeric left field on published clip");

    let expected = f64::from(GUTTER + (-f64::from(f32::MAX) / 4.0) as f32);
    assert!(left.is_finite(), "clamped left pixel must stay finite, got {left}");
    assert_eq!(left, expected);
}
