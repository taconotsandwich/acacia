use super::*;

fn stale_project() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("acacia.toml"),
        concat!(
            "[project]\nname = \"gate-test\"\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
        ),
    )
    .unwrap();
    let source = root.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("Game.csproj"), "<Project Sdk=\"Acacia.Sdk\" />").unwrap();
    std::fs::write(source.join("Player.cs"), "").unwrap();
    root
}

#[test]
fn completed_check_binds_one_decision_to_the_measured_project() {
    let project = stale_project();
    let (sender, receiver) = mpsc::channel();
    let mut gate = PlayBuildGate {
        checking: Some((project.path().to_owned(), receiver)),
        pending: None,
    };
    assert!(!gate.begin(project.path(), BuildRoles::CLIENT).unwrap());
    assert!(matches!(gate.poll(project.path()), PlayBuildPoll::Pending));
    assert!(
        sender
            .send(check_play_builds(project.path(), BuildRoles::CLIENT))
            .is_ok()
    );
    let PlayBuildPoll::Ready(Ok(check)) = gate.poll(project.path()) else {
        panic!("completed build check");
    };
    let prompt = check.prompt().unwrap();
    assert_eq!(prompt.title, "Rebuild Scripts");
    assert!(!prompt.reason.is_empty());
    assert!(!gate.begin(project.path(), BuildRoles::CLIENT).unwrap());
    assert_eq!(
        gate.take_pending(project.path()),
        Some(PendingPlayBuilds {
            scripts: BuildRoles::CLIENT,
            native_plugins: BuildRoles::default(),
        })
    );
    assert!(gate.take_pending(project.path()).is_none());
    assert!(matches!(gate.poll(project.path()), PlayBuildPoll::Cancelled));
}

#[test]
fn cancelled_or_replaced_project_never_receives_a_pending_build_decision() {
    let project = stale_project();
    let other = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let mut gate = PlayBuildGate {
        checking: Some((project.path().to_owned(), receiver)),
        pending: None,
    };
    assert!(
        sender
            .send(check_play_builds(project.path(), BuildRoles::CLIENT))
            .is_ok()
    );
    assert!(matches!(gate.poll(other.path()), PlayBuildPoll::Cancelled));
    assert!(gate.take_pending(other.path()).is_none());
    assert!(gate.take_pending(project.path()).is_none());
    gate.pending = Some((
        project.path().to_owned(),
        PendingPlayBuilds {
            scripts: BuildRoles::CLIENT,
            native_plugins: BuildRoles::CLIENT,
        },
    ));
    assert!(gate.take_pending(other.path()).is_none());
    assert!(gate.take_pending(project.path()).is_none());
    gate.pending = Some((
        project.path().to_owned(),
        PendingPlayBuilds {
            scripts: BuildRoles::CLIENT,
            native_plugins: BuildRoles::CLIENT,
        },
    ));
    gate.cancel();
    assert!(gate.take_pending(project.path()).is_none());
}

#[test]
fn worker_failure_finishes_the_check_without_leaving_a_rebuild_pending() {
    let root = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let mut gate = PlayBuildGate {
        checking: Some((root.path().to_owned(), receiver)),
        pending: None,
    };
    drop(sender);
    assert!(matches!(gate.poll(root.path()), PlayBuildPoll::Ready(Err(_))));
    assert!(gate.take_pending(root.path()).is_none());
    assert!(matches!(gate.poll(root.path()), PlayBuildPoll::Cancelled));
}
