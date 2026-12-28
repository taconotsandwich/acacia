use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Wake, Waker};

use super::*;

struct FlagWake(AtomicBool);

impl Wake for FlagWake {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Release);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.store(true, Ordering::Release);
    }
}

#[cfg(unix)]
#[test]
fn a_second_launcher_start_focuses_the_first() {
    let temp = tempfile::tempdir().unwrap();
    let acacia_paths = AcaciaPaths::from_root(temp.path().join("home"));
    let paths = LauncherInstancePaths::in_dirs(&acacia_paths, &temp.path().join("runtime"));
    let store = LauncherStore::new(acacia_paths);

    let woken = Arc::new(FlagWake(AtomicBool::new(false)));
    let waker = Waker::from(Arc::clone(&woken));

    let primary = match LauncherInstance::start(&paths, &store, Some(waker)).unwrap() {
        StartLauncherOutcome::Primary(instance) => instance,
        StartLauncherOutcome::FocusedExisting => panic!("first launcher start must own the lock"),
    };
    assert_eq!(primary.take_requests(), LauncherRequests::default());
    assert!(!woken.0.load(Ordering::Acquire));

    assert!(matches!(
        LauncherInstance::start(&paths, &store, None).unwrap(),
        StartLauncherOutcome::FocusedExisting
    ));
    assert_eq!(
        primary.take_requests(),
        LauncherRequests {
            focus: true,
            rescan: true,
            open_files: Vec::new(),
        }
    );
    assert!(woken.0.load(Ordering::Acquire));
    assert_eq!(primary.take_requests(), LauncherRequests::default());

    let handoff = vec![PathBuf::from("/tmp/handoff/handoff.acaprj")];
    assert!(matches!(
        LauncherInstance::start_with_open_files(&paths, &store, None, &handoff).unwrap(),
        StartLauncherOutcome::FocusedExisting
    ));
    assert_eq!(
        primary.take_requests(),
        LauncherRequests {
            focus: true,
            rescan: true,
            open_files: handoff,
        }
    );

    assert!(acacia_editor_protocol::launcher::focus(&paths.socket).unwrap());
    assert!(primary.take_requests().focus);

    drop(primary);
    assert!(!acacia_editor_protocol::launcher::focus(&paths.socket).unwrap());

    assert!(matches!(
        LauncherInstance::start(&paths, &store, None).unwrap(),
        StartLauncherOutcome::Primary(_)
    ));
}
