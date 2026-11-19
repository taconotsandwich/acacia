use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn idle_video_plugin_reaps_finished_workers_without_waiting_for_live_ones() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::VideoPlugin);
    let (release, wait) = mpsc::channel::<()>();
    let blocked = std::thread::spawn(move || {
        let _ = wait.recv();
    });
    let blocked_id = blocked.thread().id();
    detach(blocked);
    let finished = std::thread::spawn(|| {});
    let finished_id = finished.thread().id();
    while !finished.is_finished() {
        std::thread::yield_now();
    }
    detach(finished);

    app.update();
    let (still_finished, still_blocked) = {
        let workers = DETACHED.lock().unwrap();
        (
            workers
                .iter()
                .any(|worker| worker.thread().id() == finished_id),
            workers
                .iter()
                .any(|worker| worker.thread().id() == blocked_id),
        )
    };
    drop(release);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        reap();
        if !DETACHED
            .lock()
            .unwrap()
            .iter()
            .any(|worker| worker.thread().id() == blocked_id)
        {
            break;
        }
        assert!(Instant::now() < deadline, "retired worker did not finish");
        std::thread::yield_now();
    }
    assert!(!still_finished, "idle frame retained a completed worker");
    assert!(still_blocked, "idle frame lost an unfinished worker");
}
