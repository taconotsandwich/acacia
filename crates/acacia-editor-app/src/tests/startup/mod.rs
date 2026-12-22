use super::*;

#[test]
fn a_start_from_the_launcher_opens_with_the_boot_step_on_its_backend() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path().join("startup"));
    let startup = EditorStartup::open(Some(files.dir().as_os_str()), "metal");

    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.pid, std::process::id());
    assert_eq!(snapshot.steps.len(), 1);
    assert_eq!(snapshot.steps[0].step, StartupStep::Boot);
    assert_eq!(snapshot.steps[0].detail, "Metal");

    startup.report(StartupEvent::Step {
        step: StartupStep::Packages,
        detail: String::new(),
    });
    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.running().map(|step| step.step), Some(StartupStep::Packages));
}
