use super::*;
use crate::{editor_services::EditorServiceInputs, viewport_contract::ViewportRenderer};
use std::{cell::RefCell, rc::Rc};

#[test]
fn a_service_request_without_services_disconnects_before_waking_its_caller() {
    use std::sync::{Arc, Mutex, mpsc};
    struct ReplyWake {
        reply: Mutex<Option<mpsc::Receiver<()>>>,
        checked: mpsc::Sender<bool>,
    }
    impl std::task::Wake for ReplyWake {
        fn wake(self: Arc<Self>) {
            let ready = matches!(
                self.reply.lock().unwrap().as_ref().unwrap().try_recv(),
                Err(mpsc::TryRecvError::Disconnected)
            );
            self.checked.send(ready).unwrap();
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let thread = SessionThread::spawn(move || isolated_session(recents)).unwrap();
    let handle = thread.handle();
    let (release, held) = mpsc::channel();
    let (entered, busy) = mpsc::channel();
    let worker = {
        let handle = handle.clone();
        std::thread::spawn(move || {
            handle.with_session(move |_| {
                entered.send(()).unwrap();
                held.recv().unwrap();
            })
        })
    };
    busy.recv().unwrap();
    let (checked, result) = mpsc::channel();
    let observer = Arc::new(ReplyWake {
        reply: Mutex::new(None),
        checked,
    });
    let reply = handle
        .request_services(|_| (), std::task::Waker::from(observer.clone()))
        .unwrap();
    *observer.reply.lock().unwrap() = Some(reply);
    release.send(()).unwrap();
    let ready = result.recv_timeout(Duration::from_secs(5)).unwrap();
    worker.join().unwrap();
    thread.stop().unwrap();
    assert!(ready, "the UI woke before the request could be collected");
}

#[test]
fn service_initialization_failure_is_returned_without_an_orphan_thread() {
    let error = SessionThread::spawn_services(|| Err("cannot open project".to_owned()))
        .err()
        .expect("the constructor failed");
    assert!(
        matches!(error, SessionThreadError::Initialization(message) if message == "cannot open project")
    );
}

#[test]
fn live_services_share_session_queries_commands_and_lifecycle() {
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let thread = SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(isolated_session(recents))),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            }),
            logs,
        })
    })
    .unwrap();
    let handle = thread.handle();
    let owner = handle
        .with_services(|services| {
            services.session().borrow_mut().activate_tool("move");
            std::thread::current().id()
        })
        .unwrap();
    assert_eq!(handle.read().snapshot.active_tool.as_str(), "move");
    assert_ne!(owner, std::thread::current().id());
    assert_eq!(
        handle.with_session(|_| std::thread::current().id()),
        Some(owner)
    );
    let undo = handle.dispatch(EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO));
    assert!(undo.is_success(), "{undo:?}");
    assert_eq!(handle.read().snapshot.active_tool.as_str(), "select");
    assert!(
        handle
            .command(|session| session.new_world(None))
            .unwrap()
            .is_success()
    );
    assert!(
        handle
            .command(|session| session.create_node())
            .unwrap()
            .is_success()
    );
    let selected_node = handle.read().snapshot.selected_node_id.clone();
    assert!(!selected_node.is_empty());
    assert_eq!(
        handle
            .with_services(|services| services.render().selected_viewport_node_id())
            .unwrap(),
        Some(selected_node)
    );
    assert!(
        handle
            .dispatch(EditorHostRequest::new(api::WORLD_SELECTION_CLEAR))
            .is_success()
    );
    assert_eq!(
        handle.with_services(|services| services.render().selected_viewport_node_id()),
        Some(None)
    );
    let panel = acacia_editor::panels::PROFILER;
    let selected = handle.dispatch(
        EditorHostRequest::new(api::DOCK_SELECT_PANEL)
            .with_argument("panel", EditorHostValue::String(panel.to_owned())),
    );
    assert!(selected.is_success(), "{selected:?}");
    assert_eq!(
        handle.with_services(move |services| services.dock().borrow().is_panel_visible(panel)),
        Some(true)
    );
    thread.stop().unwrap();
    assert_eq!(handle.with_services(|_| ()), None);
    assert_eq!(
        handle.dispatch(EditorHostRequest::new(api::UNDO_EDITOR_UNDO_REDO)),
        SessionHandle::closed().response
    );
}
