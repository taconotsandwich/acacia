use super::*;

#[cfg(unix)]
mod declaration_reload;

#[test]
fn finishing_only_releases_the_matching_build() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (_platform_tx, platform_rx) = std::sync::mpsc::channel();
    let first = EditorJobId::from_u64(7);
    let other = EditorJobId::from_u64(8);
    let mut work = BuildWork {
        script_tx: tx,
        script_rx: std::sync::mpsc::channel().1,
        native_plugin_tx: std::sync::mpsc::channel().0,
        native_plugin_rx: std::sync::mpsc::channel().1,
        platform_tx: std::sync::mpsc::channel().0,
        platform_rx,
        active: Some(ActiveBuild {
            job_id: first,
            kind: BuildKind::Scripts,
            cancel: BuildCancelHandle::new(),
            worker: None,
        }),
        deferred_play: Some(first),
        follow_up_script_build: Some(first),
    };

    work.finish(other);
    assert!(work.owns(first, BuildKind::Scripts));
    assert_eq!(work.deferred_play, Some(first));
    assert_eq!(work.follow_up_script_build, Some(first));

    work.finish(first);
    assert!(work.active.is_none());
    assert!(work.deferred_play.is_none());
    assert!(work.follow_up_script_build.is_none());
}

/// A plugin build that chains into a script build must hand over the deferred
/// play rather than keeping it: entering play after the plugins are built but
/// before the scripts are would run the previously compiled managed code.
#[test]
fn a_chained_plugin_build_hands_its_deferred_play_to_the_script_build() {
    let plugins = EditorJobId::from_u64(11);
    let scripts = EditorJobId::from_u64(12);
    let mut work = BuildWork::new();
    work.active = Some(ActiveBuild {
        job_id: plugins,
        kind: BuildKind::NativePlugins,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });
    work.deferred_play = Some(plugins);
    work.follow_up_script_build = Some(plugins);

    work.finish(plugins);
    assert!(work.deferred_play.is_none());
    assert!(work.follow_up_script_build.is_none());

    // The chained build then claims the lease and the deferred play for itself.
    work.active = Some(ActiveBuild {
        job_id: scripts,
        kind: BuildKind::Scripts,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });
    work.deferred_play = Some(scripts);
    assert!(work.owns(scripts, BuildKind::Scripts));
    assert!(!work.owns(plugins, BuildKind::NativePlugins));
}

#[test]
fn cancellation_retains_the_lease_until_the_worker_settles() {
    let job_id = EditorJobId::from_u64(9);
    let mut work = BuildWork::new();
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
    let mut work = BuildWork::new();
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
