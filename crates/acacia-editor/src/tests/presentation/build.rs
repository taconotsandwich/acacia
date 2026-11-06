use super::*;
use crate::{session::EditorSession, state::EditorState};

fn manifest(root: &Path, packages: &[&str]) {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(root.join("acacia.toml"), format!("[project]\nname = \"build\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{enabled}]\n")).unwrap();
}

fn session(root: &Path) -> EditorSession {
    let mut state = EditorState::default();
    state.set_project("Build", root.display().to_string(), "Loaded");
    EditorSession::from_state(state)
}

#[test]
fn build_choices_follow_package_tokens_and_reject_disabled_targets() {
    let temp = tempfile::tempdir().unwrap();
    manifest(
        temp.path(),
        &[
            "acacia-platform-macos",
            "acacia-platform-android",
            "acacia-platform-web",
        ],
    );
    let mut session = session(temp.path());
    let panel = BuildPanel::from_snapshot(&session.snapshot());
    assert_eq!(
        panel
            .targets
            .iter()
            .map(|target| target.token)
            .collect::<Vec<_>>(),
        ["macos", "android", "web"]
    );
    assert!(session.set_build_target("android").is_success());
    session.set_build_release(true);
    manifest(
        temp.path(),
        &["acacia-platform-linux", "acacia-platform-android"],
    );
    let panel = BuildPanel::from_snapshot(&session.snapshot());
    assert_eq!(
        panel.targets[panel.selected_index as usize].token,
        "android"
    );
    assert!(panel.release);
    assert!(panel.run_supported);
    assert!(!session.set_build_target("web").is_success());
    assert_eq!(
        session
            .presentation()
            .build
            .target_for_project(temp.path())
            .unwrap()
            .token,
        "android"
    );
    manifest(temp.path(), &["acacia-platform-linux"]);
    assert!(
        session
            .presentation()
            .build
            .target_for_project(temp.path())
            .is_err()
    );
    assert_eq!(
        BuildPanel::from_snapshot(&session.snapshot()).selected_index,
        -1
    );
}

#[test]
fn default_build_target_prefers_host_and_no_targets_is_explicit() {
    let temp = tempfile::tempdir().unwrap();
    let package = format!("acacia-platform-{}", host_target_token());
    manifest(temp.path(), &[&package, "acacia-platform-web"]);
    let view = BuildView::default();
    assert_eq!(
        view.target_for_project(temp.path()).unwrap().token,
        host_target_token()
    );
    manifest(temp.path(), &["acacia-platform-build"]);
    assert!(view.target_for_project(temp.path()).is_err());
    let panel = BuildPanel::from_snapshot(&session(temp.path()).snapshot());
    assert!(panel.targets.is_empty());
    assert_eq!(panel.selected_index, -1);
    assert!(!panel.run_supported);
}
