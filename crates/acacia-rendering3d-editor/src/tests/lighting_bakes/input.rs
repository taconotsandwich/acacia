use super::*;

#[test]
fn saved_input_uses_actual_document_identity_and_rejects_colliding_unsaved_hint() {
    crate::initialize_editor_registry();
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
fn changed_scene_or_invalid_profile_is_rejected_without_publication() {
    let (project, session) = saved();
    let input = Input::saved(&session).unwrap();
    std::fs::write(
        project.path().join("assets/profile.acaciadata"),
        "type = \"LightingBakeProfile\"\nsamples = 0\n",
    )
    .unwrap();
    assert!(input.profile(Some("assets/profile.acaciadata")).is_err());
    assert!(input.profile(Some("../outside.acaciadata")).is_err());
    let profile = input.profile(None).unwrap();
    assert_eq!(profile, LightingBakeProfile::default());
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
        2
    );
}
