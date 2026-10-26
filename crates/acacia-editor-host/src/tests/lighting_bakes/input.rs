use super::*;

#[test]
fn saved_input_uses_actual_document_identity_and_rejects_colliding_unsaved_hint() {
    let (project, session) = saved();
    let input = Input::saved(&session).unwrap();
    assert!(input.current(&session));
    assert!(input.source_unchanged());
    let mut state = EditorState::default();
    state.set_project("Lighting", project.path().to_string_lossy(), "Ready");
    state.new_world("assets/scene.acacia");
    let unsaved = EditorSession::from_state(state);
    assert!(Input::saved(&unsaved).is_err());
    assert!(!input.current(&unsaved));
    assert_eq!(
        std::fs::read_dir(project.path().join("assets"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn changed_saved_scene_is_rejected_before_publication() {
    let (project, session) = saved();
    let input = Input::saved(&session).unwrap();
    let mut source = std::fs::read(&input.scene).unwrap();
    source.extend_from_slice(b"\n# external edit\n");
    std::fs::write(&input.scene, source).unwrap();
    assert!(!input.current(&session));
    assert!(!input.source_unchanged());
    assert!(session.jobs().is_empty());
    assert_eq!(
        std::fs::read_dir(project.path().join("assets"))
            .unwrap()
            .count(),
        1
    );
}
