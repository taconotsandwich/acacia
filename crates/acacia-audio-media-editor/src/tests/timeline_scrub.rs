use super::*;

fn queued_worker() -> (Worker, Receiver<Grain>, Arc<Mutex<ScrubStatus>>) {
    let (sender, receiver) = channel();
    let status = Arc::new(Mutex::new(ScrubStatus {
        workers: 1,
        ..ScrubStatus::default()
    }));
    let worker = Worker {
        grains: Some(sender),
        thread: None,
        status: status.clone(),
    };
    (worker, receiver, status)
}

fn grain() -> Grain {
    Grain {
        file: PathBuf::from("cue.wav"),
        at: 1.0,
        output: PreviewOutput::Manual,
    }
}

#[test]
fn a_queued_scrub_is_not_idle() {
    // Keep the receiver off-thread so the request cannot be processed yet.
    let (worker, receiver, status) = queued_worker();
    assert!(worker.post(grain()));
    {
        let queued = lock(&status);
        assert_eq!(queued.grains, 0);
        assert!(!queued.is_idle(), "{queued:?}");
    }
    receiver.recv().unwrap();
    publish(
        &status,
        &[],
        Pass {
            asked: 1,
            ..Pass::default()
        },
    );
    let complete = lock(&status).clone();
    assert_eq!(complete.grains, 1);
    assert!(complete.is_idle(), "{complete:?}");
}

#[test]
fn a_failed_scrub_post_leaves_no_pending_work() {
    let (worker, receiver, status) = queued_worker();
    drop(receiver);
    assert!(!worker.post(grain()));
    let status = lock(&status);
    assert_eq!(status.grains, 0);
    assert!(status.is_idle(), "{status:?}");
}
