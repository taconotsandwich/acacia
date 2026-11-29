use super::*;
use std::sync::atomic::AtomicUsize;

#[test]
fn a_closed_session_does_not_keep_requesting_window_frames() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let thread = SessionThread::spawn(move || {
        EditorSession::default().with_launcher(LauncherService::with_recents_path(recents))
    })
    .unwrap();
    let handle = thread.handle();
    thread.stop().unwrap();
    let demand = FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    let mut world = world_with_main_window(None);
    world.insert_resource(handle);
    world.insert_resource(demand.clone());
    world.insert_resource(EditorDock::default());
    world.insert_resource(DockWindows::default());
    let mut frames = 0;
    for _ in 0..8 {
        if demand.take_work().update {
            sync(&mut world);
            frames += 1;
        }
    }
    assert!(
        !demand.has_update_work(),
        "the closed session keeps waking the window"
    );
    assert!(frames <= 2, "the failed request ran for {frames} frames");
}

#[test]
fn dock_sync_completes_frames_while_the_session_is_busy() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let thread = SessionThread::spawn(move || {
        EditorSession::default().with_launcher(LauncherService::with_recents_path(recents))
    })
    .unwrap();
    let handle = thread.handle();
    let (release, held) = mpsc::channel();
    let (entered, busy) = mpsc::channel();
    let session = {
        let handle = handle.clone();
        std::thread::spawn(move || {
            handle.with_session(move |_| {
                entered.send(()).unwrap();
                held.recv().unwrap();
            });
        })
    };
    busy.recv().unwrap();
    assert!(
        !handle.submitting(),
        "ordinary session work is not a submitted import"
    );
    let frames = Arc::new(AtomicUsize::new(0));
    let (done, complete) = mpsc::channel();
    let released_after = {
        let frames = frames.clone();
        std::thread::spawn(move || {
            // A watchdog breaks the dependency cycle on the broken version.
            // The verdict is how many frames completed before the session
            // was released, regardless of how long those frames took.
            let _ = complete.recv_timeout(Duration::from_secs(5));
            let completed = frames.load(Ordering::SeqCst);
            release.send(()).unwrap();
            completed
        })
    };
    let mut world = world_with_main_window(None);
    world.insert_resource(handle);
    world.insert_resource(FrameDemand::default());
    world.insert_resource(EditorDock::default());
    world.insert_resource(DockWindows::default());
    for _ in 0..3 {
        sync(&mut world);
        frames.fetch_add(1, Ordering::SeqCst);
    }
    let _ = done.send(());
    let completed = released_after.join().unwrap();
    session.join().unwrap();
    thread.stop().unwrap();
    assert_eq!(
        completed, 3,
        "dock sync blocked presentation behind session work"
    );
}

#[test]
fn a_new_canvas_paints_within_four_frames_while_the_session_is_busy() {
    let (mut app, thread, _) = driver::service_fixture();
    let (window, canvas) = super::super::create_canvas_window(&mut app.world, "Inspector").unwrap();
    app.world.resource_mut::<WindowCommands>().queue.clear();
    let mut frame = app.world.resource::<EditorDock>().frames[&0].clone();
    frame.owner = acacia_editor::dock::controller::DockWindow::Floating("inspector".into());
    frame
        .leaves
        .retain(|leaf| leaf.selected_panel == "inspector");
    let leaf = &mut frame.leaves[0];
    (leaf.x, leaf.y, leaf.w, leaf.h) = (0.0, 0.0, 520.0, 620.0);
    frame.splitters.clear();
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .insert(window.0, frame);
    acacia_runtime::NativeScriptHost::attach_authored(&mut app).unwrap();
    let (release, held) = mpsc::channel();
    let (entered, busy) = mpsc::channel();
    let handle = thread.handle();
    let session = std::thread::spawn(move || {
        handle.with_session(move |_| {
            entered.send(()).unwrap();
            held.recv().unwrap();
        });
    });
    busy.recv().unwrap();
    let frames = Arc::new(AtomicUsize::new(0));
    let (done, complete) = mpsc::channel();
    let released_after = {
        let frames = frames.clone();
        std::thread::spawn(move || {
            let _ = complete.recv_timeout(Duration::from_secs(5));
            let completed = frames.load(Ordering::SeqCst);
            release.send(()).unwrap();
            completed
        })
    };
    let mut painted = None;
    for tick in 1..=4 {
        driver::host_frame(&mut app);
        frames.fetch_add(1, Ordering::SeqCst);
        let store = app.world.resource::<acacia_ui_mount::UiDocumentStore>();
        if let Some(document) = store.get(canvas)
            && document
                .element_handle("dock-redock")
                .is_some_and(|element| document.semantics().get(element).is_some())
        {
            painted.get_or_insert(tick);
        }
    }
    let _ = done.send(());
    let completed = released_after.join().unwrap();
    session.join().unwrap();
    app.shutdown().unwrap();
    thread.stop().unwrap();
    eprintln!("new canvas chrome appeared at frame {painted:?}");
    assert_eq!(
        completed, 4,
        "the new canvas waited for unrelated session work"
    );
    assert!(
        painted.is_some(),
        "no panel chrome after four frames: {painted:?}"
    );
}
