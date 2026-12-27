use acacia_editor::{
    presentation::{GameViewSize, game_view::GameViewScale},
    session::EditorSession,
    state::EditorState,
};
use acacia_paths::AcaciaPaths;
use std::path::Path;

fn open(root: &Path, paths: &AcaciaPaths) -> EditorSession {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.set_project("View", root.display().to_string(), "Loaded");
    let mut session = EditorSession::from_state(state);
    session.set_user_paths(Some(paths.clone()));
    session
}

#[test]
fn game_view_state_round_trips_per_project_beside_the_scene_view_state() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(temp.path().join("editor-state"));
    let root = temp.path().join("project-a");
    let scene = paths.scene_view_file(&root);
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    let unrelated_state = "mode = \"2d\"\n";
    std::fs::write(&scene, unrelated_state).unwrap();
    let mut session = open(&root, &paths);
    session
        .upsert_game_view_custom(None, "Portrait", GameViewSize::Aspect { width: 3, height: 5 })
        .unwrap();
    session.set_game_view_scale(GameViewScale::Pixels(2.0)).unwrap();
    let expected = session.snapshot().presentation.game_view;
    let restored = open(&root, &paths);
    assert_eq!(restored.snapshot().presentation.game_view, expected);
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), unrelated_state);
    let other = open(&temp.path().join("project-b"), &paths);
    assert_eq!(other.game_view_size(), GameViewSize::Free);
    assert_eq!(other.snapshot().presentation.game_view.scale, GameViewScale::Fit);
    let mut session = open(&root, &paths);
    session.set_game_view_profile(1).unwrap();
    assert!(matches!(
        open(&root, &paths).game_view_size(),
        GameViewSize::Player { .. }
    ));
}

#[test]
fn invalid_saved_entry_is_dropped_with_one_console_message_and_choice_falls_back() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(temp.path().join("editor-state"));
    let root = temp.path().join("project");
    let mut session = open(&root, &paths);
    session
        .upsert_game_view_custom(
            None,
            "Square",
            GameViewSize::Fixed {
                width: 512,
                height: 512,
            },
        )
        .unwrap();
    session
        .upsert_game_view_custom(
            None,
            "Broken",
            GameViewSize::Fixed {
                width: 1024,
                height: 1024,
            },
        )
        .unwrap();
    session.set_game_view_scale(GameViewScale::Pixels(2.0)).unwrap();
    let path = paths.scene_view_file(&root).with_file_name("game-view.toml");
    let mut saved: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    saved.get_mut("custom").unwrap().as_array_mut().unwrap()[1]["size"]["width"] = toml::Value::Integer(0);
    std::fs::write(&path, toml::to_string(&saved).unwrap()).unwrap();
    let restored = open(&root, &paths);
    let snapshot = restored.snapshot();
    assert_eq!(restored.game_view_size(), GameViewSize::Free);
    assert_eq!(snapshot.presentation.game_view.scale, GameViewScale::Pixels(2.0));
    assert_eq!(
        snapshot
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("saved Game View"))
            .count(),
        1
    );
}

#[test]
fn integer_fit_scale_persists_at_schema_zero() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(temp.path().join("editor-state"));
    let root = temp.path().join("project-integer-fit");
    let mut session = open(&root, &paths);
    session.set_game_view_scale(GameViewScale::IntegerFit).unwrap();

    let saved_path = paths.scene_view_file(&root).with_file_name("game-view.toml");
    let text = std::fs::read_to_string(&saved_path).unwrap();
    assert!(text.contains("schema = 0"), "{text}");
    assert!(text.contains("mode = \"integer-fit\""), "{text}");

    let restored = open(&root, &paths);
    assert_eq!(
        restored.snapshot().presentation.game_view.scale,
        GameViewScale::IntegerFit
    );
}
