use super::*;
use crate::{
    editor_services::EditorServiceInputs, render_coordinator::VisibleRenderers,
    session_thread::SessionThread, viewport_contract::ViewportRenderer,
};
use acacia_editor_protocol::{routes::api, EditorHostRequest};

fn invoke(api: &str) -> EditorHostResponse {
    let request = acacia_editor_protocol::encode_request(&EditorHostRequest::new(api)).unwrap();
    let length = unsafe {
        dispatch(
            request.as_ptr(),
            request.len() as i32,
            std::ptr::null_mut(),
            0,
        )
    };
    assert!(length > 0);
    let mut output = vec![0; length as usize];
    assert_eq!(
        unsafe { dispatch(std::ptr::null(), 0, output.as_mut_ptr(), length) },
        length
    );
    acacia_editor_protocol::decode_response(std::str::from_utf8(&output).unwrap()).unwrap()
}

#[test]
fn callbacks_reach_the_live_session_only_on_its_owner_thread() {
    let thread = SessionThread::spawn_services(|| {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::new())),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: ViewportRenderer::new(1, 1),
                asset_preview: ViewportRenderer::new(1, 1),
                game_view: ViewportRenderer::new(1, 1),
            },
            thumbnail_renderer: ViewportRenderer::new(1, 1),
            logs,
        })
    })
    .unwrap();
    let handle = thread.handle();
    assert!(!invoke(api::SCRIPTING_LOCK_SCRIPT_RELOAD).is_success());
    let response = handle
        .with_services(|_| invoke(api::SCRIPTING_LOCK_SCRIPT_RELOAD))
        .unwrap();
    assert!(response.is_success(), "{response:?}");
    let response = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE));
    let acacia_editor_protocol::EditorHostValue::Object(fields) = response.value.unwrap() else {
        panic!("reload state must be an object")
    };
    assert_eq!(fields["locked"].as_bool(), Some(true));
    let (detached, restored) = handle
        .with_services(|_| {
            let detached = {
                let _detached = DetachedHostScope::enter();
                invoke(api::SCRIPTING_SCRIPT_RELOAD_STATE)
            };
            (detached, invoke(api::SCRIPTING_SCRIPT_RELOAD_STATE))
        })
        .unwrap();
    assert!(!detached.is_success(), "{detached:?}");
    assert!(restored.is_success(), "{restored:?}");
    assert!(!invoke(api::SCRIPTING_UNLOCK_SCRIPT_RELOAD).is_success());
    thread.stop().unwrap();
    assert!(!invoke(api::SCRIPTING_UNLOCK_SCRIPT_RELOAD).is_success());
}
