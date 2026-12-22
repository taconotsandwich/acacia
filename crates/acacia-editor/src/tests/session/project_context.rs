use std::path::Path;

use acacia_editor_protocol::editor_lock::{
    EditorLock, EditorLockError, EditorPresence, HostMode, editor_dir, find_editor,
};
use acacia_node::NodeFile;

use crate::{
    play::{PlayError, PlayLog, PlayModeBackend, PlaySessionState, PlayStepResult, PlayViewport},
    project::ProjectLock,
    state::ConsoleEntry,
};

use super::*;

#[derive(Debug)]
struct ReplacementBackend {
    active: bool,
    world: Option<NodeFile>,
    error_on_enter: bool,
    fail_on_enter: bool,
}

impl ReplacementBackend {
    fn inactive_with_error_log() -> Self {
        Self {
            active: false,
            world: None,
            error_on_enter: true,
            fail_on_enter: false,
        }
    }

    fn inactive() -> Self {
        Self {
            active: false,
            world: None,
            error_on_enter: false,
            fail_on_enter: false,
        }
    }

    fn failing_enter() -> Self {
        Self {
            active: false,
            world: None,
            error_on_enter: false,
            fail_on_enter: true,
        }
    }
}

impl PlayModeBackend for ReplacementBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, world: &NodeFile, _project_root: &Path) -> Result<PlayStepResult, PlayError> {
        if self.fail_on_enter {
            return Err(PlayError::backend("replacement enter failed"));
        }
        if self.active {
            return Err(PlayError::AlreadyActive);
        }
        self.active = true;
        self.world = Some(world.clone());
        let logs = if self.error_on_enter {
            vec![PlayLog::error("replacement backend error")]
        } else {
            Vec::new()
        };
        Ok(PlayStepResult {
            frame: 0,
            logs,
            failed_loads: Vec::new(),
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if !self.active {
            return Err(PlayError::NotActive);
        }
        Ok(PlayStepResult {
            frame: u64::from(frames),
            logs: Vec::new(),
            failed_loads: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

fn replacement_manifest(_project_root: &Path) -> Result<DescriptorManifest, Box<dyn std::error::Error + Send + Sync>> {
    let descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("test.replacement.Marker").unwrap(),
        "ReplacementMarker",
        "Replacement Marker",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    Ok(manifest)
}

fn failing_manifest(_project_root: &Path) -> Result<DescriptorManifest, Box<dyn std::error::Error + Send + Sync>> {
    Err("resolver refused candidate".into())
}

#[test]
fn replacement_is_transactional_and_preserves_session_dependencies_and_preferences() {
    let temp = tempfile::tempdir().unwrap();
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in; the import service has
    // always reported the resolved one.
    let root = temp.path().canonicalize().unwrap();
    let first_root = root.join("first");
    let second_root = root.join("second");
    let (mut session, _) = EditorSession::create_project(&first_root, None).unwrap();
    EditorSession::create_project(&second_root, None).unwrap();
    session = session.with_launcher(LauncherService::with_recents_path(temp.path().join("recents.toml")));
    session.register_existing_project(&first_root).unwrap();
    session.replace_component_editors([("test.replacement.Marker".to_string(), false)], None);

    session.set_settings_categories(player_settings_categories());
    session.set_component_manifest_resolver(replacement_manifest);
    session.set_console_error_pause_enabled(true);
    session.set_console_collapse_enabled(true);
    session.set_console_clear_on_play(true);
    session.set_script_change_policy(ScriptChangePolicy::ReloadAfterPlay);
    session.set_script_reload_state(ScriptReloadState::Building);
    session.lock_script_reload();
    let old_job = session.enqueue_job(EditorJobKind::Custom("old".to_string()), "old job");
    session.add_run_job(RunJobSnapshot {
        id: "session:1".into(),
        label: "old job".into(),
        status: EditorJobStatus::Running,
        progress_percent: 0,
        message: String::new(),
        queued_at_ms: 1,
        started_at_ms: Some(1),
        duration_ms: None,
    });
    session.push_console_entry(ConsoleEntry::info("old project", "test"));
    session
        .install_play_backend(ReplacementBackend::inactive_with_error_log())
        .unwrap();
    let first_import_service = session.project_import_service().unwrap();

    session.replace_project(&second_root).unwrap();

    assert_eq!(session.project_path(), second_root.to_string_lossy());
    assert!(session.jobs().is_empty());
    assert!(
        session.run_jobs().is_empty(),
        "a run belongs to the project it was made in"
    );
    let new_job = session.enqueue_job(EditorJobKind::Custom("new".to_string()), "new job");
    assert_eq!(new_job.value(), old_job.value() + 1, "an id names one job");
    assert_eq!(session.script_reload_state(), ScriptReloadState::Idle);
    assert!(!session.script_reload_locked());
    assert_eq!(session.script_change_policy(), ScriptChangePolicy::ReloadAfterPlay);
    assert!(session.console_collapse_enabled());
    assert!(session.console_clear_on_play());
    let replacement_import_service = session.project_import_service().unwrap();
    assert_eq!(first_import_service.project_root(), first_root.canonicalize().unwrap());
    assert_eq!(
        replacement_import_service.project_root(),
        second_root.canonicalize().unwrap()
    );
    assert_eq!(session.recent_projects().len(), 1);
    assert_eq!(session.component_editors(), ["test.replacement.Marker"]);

    session.select_project_settings();
    let snapshot = session.snapshot();
    assert_eq!(snapshot.inspector_sections.len(), 1);
    assert_eq!(snapshot.inspector_sections[0].title, "Player");
    assert_eq!(snapshot.component_descriptors.len(), 1);
    assert_eq!(snapshot.component_descriptors[0].display_name, "Replacement Marker");

    session.enter_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == "replacement backend error")
    );
    session.exit_play_mode().unwrap();
}

#[test]
fn replacement_discards_the_previous_workspace_history() {
    let temp = tempfile::tempdir().unwrap();
    let first_root = temp.path().join("first");
    let second_root = temp.path().join("second");
    let (mut session, _) = EditorSession::create_project(&first_root, None).unwrap();
    EditorSession::create_project(&second_root, None).unwrap();
    let original_path = first_root.join("assets/custom/player.txt");
    let renamed_path = first_root.join("assets/custom/hero.txt");
    std::fs::create_dir_all(original_path.parent().unwrap()).unwrap();
    std::fs::write(&original_path, "player").unwrap();
    session.register_asset("assets/custom/player.txt");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();

    assert_eq!(
        session.rename_asset(&asset_id, "hero.txt").status,
        EditorCommandStatus::Succeeded
    );
    assert!(session.snapshot().can_undo);
    assert!(!original_path.exists());
    assert!(renamed_path.exists());

    session.replace_project(&second_root).unwrap();

    let replacement = session.snapshot();
    assert!(!replacement.can_undo);
    assert!(!replacement.can_redo);
    assert_eq!(session.undo().status, EditorCommandStatus::NoOp);
    assert_eq!(session.redo().status, EditorCommandStatus::NoOp);
    assert!(!original_path.exists());
    assert_eq!(std::fs::read_to_string(renamed_path).unwrap(), "player");
}

#[test]
fn replacement_failure_leaves_the_current_project_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let current_root = temp.path().join("current");
    let candidate_root = temp.path().join("candidate");
    let (mut session, _) = EditorSession::create_project(&current_root, None).unwrap();
    EditorSession::create_project(&candidate_root, None).unwrap();
    session.activate_tool("rotate");
    session.enqueue_job(EditorJobKind::Custom("keep".to_string()), "keep job");
    session.set_component_manifest(replacement_manifest(&current_root).unwrap());
    session.replace_component_editors([("test.replacement.Marker".to_string(), false)], None);
    session.set_component_manifest_resolver(failing_manifest);
    let before = session.snapshot();

    let error = session.replace_project(&candidate_root).unwrap_err();

    assert!(matches!(error, ProjectReplacementError::ComponentManifest(_)));
    assert_eq!(session.snapshot(), before);
    assert_eq!(session.component_editors(), ["test.replacement.Marker"]);
}

#[test]
fn replacement_rejects_an_active_play_backend_before_loading_the_candidate() {
    let temp = tempfile::tempdir().unwrap();
    let current_root = temp.path().join("current");
    let candidate_root = temp.path().join("missing-candidate");
    let (mut session, _) = EditorSession::create_project(&current_root, None).unwrap();
    session.install_play_backend(ReplacementBackend::inactive()).unwrap();
    session.enter_play_mode().unwrap();
    let before = session.snapshot();

    let error = session.replace_project(&candidate_root).unwrap_err();

    assert!(matches!(error, ProjectReplacementError::ActivePlay));
    assert_eq!(session.snapshot(), before);
}

#[test]
fn inactive_failed_play_state_does_not_block_project_replacement() {
    let temp = tempfile::tempdir().unwrap();
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in.
    let root = temp.path().canonicalize().unwrap();
    let current_root = root.join("current");
    let candidate_root = root.join("candidate");
    let (mut session, _) = EditorSession::create_project(&current_root, None).unwrap();
    EditorSession::create_project(&candidate_root, None).unwrap();
    session
        .install_play_backend(ReplacementBackend::failing_enter())
        .unwrap();
    assert!(session.enter_play_mode().is_err());
    assert_eq!(session.play_session_state(), PlaySessionState::Failed);

    session.replace_project(&candidate_root).unwrap();

    assert_eq!(session.project_path(), candidate_root.to_string_lossy());
    assert_eq!(session.play_session_state(), PlaySessionState::Failed);
    assert!(!session.play_status().backend_active);
    assert!(
        session
            .enter_play_mode()
            .unwrap_err()
            .to_string()
            .contains("replacement enter failed")
    );
}

#[test]
fn session_snapshot_publishes_only_through_publish_snapshot() {
    let session = EditorSession::default();
    let handle = session.snapshot_handle();
    let seeded = handle.read();

    let snapshot = session.snapshot();

    assert_eq!(
        handle.version(),
        seeded.version,
        "building a snapshot to read it publishes nothing"
    );
    let published = session.publish_snapshot();
    assert!(handle.version() > seeded.version);
    assert_eq!(
        *published, snapshot,
        "the published snapshot must equal the value snapshot() returns"
    );
    assert!(std::sync::Arc::ptr_eq(&published, &handle.read().snapshot));
}

#[test]
fn the_session_rereads_the_recents_only_once_their_stamp_moves() {
    use std::time::{Duration, SystemTime};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("recents.toml");
    // Recents another window wrote, naming one project. Names of one length
    // keep the file's length, so only its time tells the stamp it changed.
    let write = |name: &str, modified: SystemTime| {
        std::fs::write(&path, format!("[[projects]]\nname = \"{name}\"\npath = \"/{name}\"\n")).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(modified).unwrap();
    };
    let published = |session: &EditorSession| -> Vec<String> {
        session
            .publish_snapshot()
            .recent_projects
            .iter()
            .map(|project| project.name.clone())
            .collect()
    };
    let read_at = SystemTime::now() - Duration::from_secs(60);
    write("First", read_at);
    let mut session = EditorSession::default().with_launcher(LauncherService::with_recents_path(&path));
    assert_eq!(published(&session), ["First"]);

    // The same length and time: the stamp vouches for the last read.
    write("Other", read_at);
    assert_eq!(published(&session), ["First"], "a publish reads no file");
    assert!(
        !session.reread_recent_projects(),
        "an unchanged stamp does not read the file"
    );
    assert_eq!(published(&session), ["First"]);

    write("Other", read_at + Duration::from_secs(30));
    assert!(session.reread_recent_projects(), "a changed stamp reads the file");
    assert_eq!(published(&session), ["Other"], "another window's write shows");

    session.clear_recent_projects().unwrap();
    assert!(published(&session).is_empty(), "the session's own write shows");
}

/// A session nobody handed a recents file registers its project and keeps
/// no recent projects.
#[test]
fn a_default_session_keeps_no_recent_projects() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    acacia_project::scaffold::create_project(
        &project,
        "project",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let mut session = EditorSession::default();

    let registered = session.register_existing_project(&project).unwrap();

    assert_eq!(registered.project.unwrap().name, "project");
    assert!(registered.recent_projects.is_empty());
    assert!(session.recent_projects().is_empty());
    assert!(session.publish_snapshot().recent_projects.is_empty());
}

fn is_open(project: &Path) -> bool {
    find_editor(project).unwrap().is_some()
}

#[test]
fn a_session_holds_the_editor_lock_of_the_project_it_has_open() {
    let temp = tempfile::tempdir().unwrap();
    let first_root = temp.path().join("first");
    let second_root = temp.path().join("second");
    EditorSession::create_project(&first_root, None).unwrap();
    EditorSession::create_project(&second_root, None).unwrap();
    let mut session = EditorSession::new();
    assert!(session.project_lock().presence().is_none());
    session.replace_project(&first_root).unwrap();
    assert!(!is_open(&first_root), "a session no editor hosts takes no lock");

    let mut session = EditorSession::new();
    session.set_project_lock(ProjectLock::of(EditorPresence::new(HostMode::Live)));
    assert!(session.project_lock().presence().is_some());
    session.replace_project(&first_root).unwrap();
    assert!(is_open(&first_root));

    session.replace_project(&second_root).unwrap();
    assert!(!is_open(&first_root));
    assert!(is_open(&second_root));

    // Another path to the open project opens it again under the same lock.
    session.replace_project(second_root.join("acacia.toml")).unwrap();
    assert!(is_open(&second_root));

    drop(session);
    assert!(!is_open(&second_root));
}

#[test]
fn a_project_another_editor_has_open_does_not_replace_the_current_one() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let current_root = root.join("current");
    let taken_root = root.join("taken");
    EditorSession::create_project(&current_root, None).unwrap();
    EditorSession::create_project(&taken_root, None).unwrap();
    let mut session = EditorSession::new();
    session.set_project_lock(ProjectLock::of(EditorPresence::new(HostMode::Headless)));
    session.replace_project(&current_root).unwrap();
    let _other = EditorLock::acquire(&taken_root, HostMode::Live).unwrap();

    let refused = session.replace_project(&taken_root).unwrap_err();

    let ProjectReplacementError::Project(refused) = refused else {
        panic!("{refused}");
    };
    assert!(
        matches!(
            &*refused,
            EditorProjectError::EditorLock(EditorLockError::AlreadyOpen { project, .. }) if *project == taken_root
        ),
        "{refused}"
    );
    assert_eq!(session.project_path(), current_root.to_string_lossy());
    assert!(is_open(&current_root));
}

#[test]
fn a_replacement_that_fails_leaves_no_lock_behind() {
    let temp = tempfile::tempdir().unwrap();
    let current_root = temp.path().join("current");
    let candidate_root = temp.path().join("candidate");
    let created_root = temp.path().join("created");
    let folder = temp.path().join("not-a-project");
    std::fs::create_dir(&folder).unwrap();
    EditorSession::create_project(&current_root, None).unwrap();
    EditorSession::create_project(&candidate_root, None).unwrap();
    let mut session = EditorSession::new();
    session.set_project_lock(ProjectLock::of(EditorPresence::new(HostMode::Live)));
    session.replace_project(&current_root).unwrap();
    session.set_component_manifest_resolver(failing_manifest);

    let unopened = session.replace_project(&folder).unwrap_err();
    assert!(matches!(unopened, ProjectReplacementError::Project(_)), "{unopened}");
    assert!(!editor_dir(&folder).exists(), "a folder with no project gets no lock");
    session.replace_project(&candidate_root).unwrap_err();
    assert!(!is_open(&candidate_root));
    assert!(
        session
            .prepare_created_project_replacement(&created_root, None)
            .is_err()
    );
    assert!(!created_root.exists());
    assert!(is_open(&current_root));
}

#[test]
fn a_created_project_is_locked_until_it_is_rolled_back() {
    let temp = tempfile::tempdir().unwrap();
    let kept_root = temp.path().join("kept");
    let dropped_root = temp.path().join("dropped");
    let mut session = EditorSession::new();
    session.set_project_lock(ProjectLock::of(EditorPresence::new(HostMode::Live)));

    let created = session
        .prepare_created_project_replacement(&dropped_root, None)
        .unwrap();
    assert!(is_open(&dropped_root));
    created.rollback_created_project().unwrap();
    assert!(!dropped_root.exists());

    let created = session.prepare_created_project_replacement(&kept_root, None).unwrap();
    session.commit_project_replacement(created);
    assert!(is_open(&kept_root));
}
