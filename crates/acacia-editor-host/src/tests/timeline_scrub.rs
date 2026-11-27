use acacia_editor::package::{SCENE_PREVIEWS, ScenePreviewProvider};
use acacia_editor::state::EditorStateError;
use acacia_node::NodeFile;

use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::viewport::ViewportRenderer;

/// The scene preview the scrub drives, standing in for the timeline
/// package's, which this crate does not link: the authored scene at any time.
#[linkme::distributed_slice(SCENE_PREVIEWS)]
static AUTHORED_SCENE: ScenePreviewProvider = ScenePreviewProvider {
    package: TIMELINE_PACKAGE,
    scene_at: authored_scene,
    scrub: no_scrub,
    stop: no_stop,
    time: no_time,
};

fn authored_scene(session: &EditorSession, _time: f32) -> Result<NodeFile, EditorStateError> {
    session.to_node_file()
}

fn no_scrub(_session: &mut EditorSession, _time: f32) {}

fn no_stop(_session: &mut EditorSession) {}

fn no_time(_session: &EditorSession) -> Option<f32> {
    None
}

fn fixture() -> Option<(RenderCoordinator, EditorSession)> {
    let gpu = crate::viewport_world::shared_test_gpu()?;
    let renderer = || ViewportRenderer::new_with_gpu(16, 16, gpu.clone());
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(renderer()),
            asset_preview: Box::new(renderer()),
            game_view: Box::new(renderer()),
        }),
        0,
    );
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    Some((render, EditorSession::from_state(state)))
}

#[test]
fn scrub_responses_capture_frames_and_restore_authoring_without_editing_it() {
    let Some((render, session)) = fixture() else {
        return;
    };
    let authored = session.to_node_file().unwrap();
    let invalid = render.scrub_timeline(&session, TimelineScrubAction::Update { time: 0.5 });
    assert!(invalid.response.error.is_some());
    assert!(invalid.playhead.is_none());
    assert!(!render.timeline_scrub_active());
    for action in [
        TimelineScrubAction::Begin { time: 0.5 },
        TimelineScrubAction::Update { time: 1.0 },
    ] {
        let update = render.scrub_timeline(&session, action);
        assert!(update.response.error.is_none(), "{:?}", update.response);
        assert!(render.timeline_scrub_active());
        let value = serde_json::to_value(update.response).unwrap();
        assert_eq!(value["value"]["width"], 16);
        assert_eq!(value["value"]["height"], 16);
        assert!(
            value["value"]["pngBase64"]
                .as_str()
                .is_some_and(|png| !png.is_empty())
        );
    }
    let ended = render.scrub_timeline(&session, TimelineScrubAction::End);
    assert_eq!(
        serde_json::to_value(ended.response).unwrap()["value"]["restored"],
        true
    );
    assert!(!render.timeline_scrub_active());
    assert!(!render.finish_timeline_scrub(&session).was_scrubbing);
    assert_eq!(session.to_node_file().unwrap(), authored);
}

#[test]
fn failed_capture_releases_scrub_ownership_and_keeps_authoring_available() {
    let Some((render, session)) = fixture() else {
        return;
    };
    render.preview_timeline_at(&session, 0.5);
    assert!(render.timeline_scrub_active());
    render.test_views_mut().viewport.apply_device_loss(true);
    let update = render.scrub_timeline(&session, TimelineScrubAction::Update { time: 1.0 });
    assert!(update.response.error.is_some());
    assert_eq!(update.playhead, Some(1.0));
    assert!(!render.timeline_scrub_active());
    assert!(session.to_node_file().is_ok());
    let subsequent = render.scrub_timeline(&session, TimelineScrubAction::Update { time: 2.0 });
    assert!(subsequent.playhead.is_none());
}
