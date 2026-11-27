use super::*;

/// A start from the launcher holds the editor lock for as long as the editor
/// keeps its report, and opens with the boot step on its backend.
#[test]
fn a_start_from_the_launcher_reports_boot_on_its_backend_and_holds_the_lock() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path().join("startup"));
    let startup = EditorStartup::open(Some(files.dir().as_os_str()), "metal");

    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.pid, std::process::id());
    assert_eq!(snapshot.steps.len(), 1);
    assert_eq!(snapshot.steps[0].step, StartupStep::Boot);
    assert_eq!(snapshot.steps[0].detail, "Metal");
    assert!(files.editor_running().unwrap());

    startup.report(StartupEvent::Step {
        step: StartupStep::Packages,
        detail: String::new(),
    });
    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.running().map(|step| step.step), Some(StartupStep::Packages));

    drop(startup);
    assert!(!files.editor_running().unwrap());
}
