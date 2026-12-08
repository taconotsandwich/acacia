use std::path::Path;

use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};

use crate::play_child::reload_needs_restart;
use crate::{PlayChild, PlayError, PlayModeBackend, PlayViewport};

#[test]
fn editor_defers_child_selection_until_a_project_is_known() {
    let mut backend = PlayChild::new();
    assert!(!backend.is_active());
    assert!(!backend.scripts_loaded());
    assert_eq!(backend.target_frame_rate(), None);
    backend
        .set_viewport(PlayViewport {
            width: 320,
            height: 200,
            ..PlayViewport::default()
        })
        .unwrap();
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
    backend.exit().unwrap();
}

#[test]
fn a_reload_restarts_the_child_only_for_a_new_executable() {
    let running = Path::new("/project/images/first/acacia-project-play");
    let rebuilt = Path::new("/project/images/second/acacia-project-play");

    assert!(
        !reload_needs_restart(Some(running), running),
        "with the same executable only C# changed, which reloads in place"
    );
    assert!(reload_needs_restart(Some(running), rebuilt));
    assert!(reload_needs_restart(None, running));
}

#[test]
fn nothing_can_be_inspected_before_a_child_is_selected() {
    let mut backend = PlayChild::new();

    assert_eq!(backend.inspection_session(), None);
    assert_eq!(
        backend.inspect(InspectionRequest {
            session: PlaySessionId::fresh(),
            domain: "fixture".to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::NoSession)
    );
}
