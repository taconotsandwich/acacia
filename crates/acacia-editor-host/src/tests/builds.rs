use super::*;

#[test]
fn finishing_only_releases_the_matching_build() {
    let first = EditorJobId::from_u64(7);
    let other = EditorJobId::from_u64(8);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id: first,
        kind: BuildKind::Scripts,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });

    work.finish(other);
    assert!(work.owns(first, BuildKind::Scripts));

    work.finish(first);
    assert!(work.active.is_none());
}

#[test]
fn cancelled_build_discards_a_late_success() {
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Build Plugins");
    session.start_job(job_id);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::NativePlugins,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });

    work.follow_up = Some((job_id, BuildFollowUp::ScriptsThenPlay));
    assert!(work.cancel_job(&mut session, job_id));
    assert!(work.follow_up.is_none());
    assert!(work.is_building());
    work.native_plugin_tx
        .send(NativePluginBuildCompletion::Success { job_id, plugins: 1 })
        .unwrap();
    let update = work.poll_completions(&mut session);

    assert!(
        matches!(update.events.as_slice(), [BuildEvent::Finished { job_id: id }] if *id == job_id)
    );
    assert_eq!(
        job_status(&session, job_id),
        Some(EditorJobStatus::Cancelled)
    );
    assert!(!work.is_building());
}

#[test]
fn stale_completion_cannot_finish_a_different_build() {
    let mut session = EditorSession::new();
    let stale = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Old build");
    let current = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Current build");
    session.start_job(current);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id: current,
        kind: BuildKind::NativePlugins,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });
    work.native_plugin_tx
        .send(NativePluginBuildCompletion::Success {
            job_id: stale,
            plugins: 1,
        })
        .unwrap();

    let update = work.poll_completions(&mut session);

    assert!(update.events.is_empty());
    assert_eq!(
        job_status(&session, current),
        Some(EditorJobStatus::Running)
    );
    assert!(work.owns(current, BuildKind::NativePlugins));
}

#[test]
fn cancellation_retains_the_lease_until_the_worker_settles() {
    let job_id = EditorJobId::from_u64(9);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Platform,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });

    assert_eq!(work.request_cancel(job_id), Some(BuildKind::Platform));
    assert!(work.owns(job_id, BuildKind::Platform));

    work.finish(job_id);
    assert!(work.active.is_none());
}

#[test]
fn shutdown_cancels_and_joins_the_active_worker() {
    let job_id = EditorJobId::from_u64(10);
    let mut work = BuildService::new();
    let cancel = BuildCancelHandle::new();
    let worker_cancel = cancel.clone();
    let (settled_tx, settled_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        while !worker_cancel.is_cancelled() {
            std::thread::yield_now();
        }
        settled_tx.send(()).expect("report settled worker");
    });
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Platform,
        cancel,
        worker: Some(worker),
    });

    work.shutdown();

    settled_rx
        .try_recv()
        .expect("shutdown must wait for the cancelled worker");
    assert!(work.active.is_none());
}

#[cfg(unix)]
#[path = "builds/declaration_reload.rs"]
mod declaration_reload;
