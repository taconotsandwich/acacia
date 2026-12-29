use std::cell::Cell;
use std::rc::Rc;

use acacia_editor_rs::EditorContextError;

use super::*;
use crate::tests::Editor;

#[test]
fn a_route_answers_with_text_or_is_reported() {
    assert_eq!(text_reply("route", json!("r1")).unwrap(), "r1");
    let error = text_reply("route", json!(7)).unwrap_err();
    assert!(
        matches!(
            &error,
            DocumentError::UnexpectedReply {
                route: "route",
                expected: "text",
                reply,
            } if reply == "7"
        ),
        "{error}"
    );
    assert_eq!(error.to_string(), "Route 'route' did not answer with text: 7");
}

#[test]
fn an_assets_bytes_arrive_decoded_and_bad_base64_is_refused() {
    let editor = Editor::new(|route, arguments| match (route, arguments["id"].as_str()) {
        (api::EDITOR_SESSION_ASSETS_READ_BYTES, Some("good")) => Ok(json!("AQID")),
        (api::EDITOR_SESSION_ASSETS_READ_BYTES, Some("bad")) => Ok(json!("not base64!")),
        _ => Err(format!("No route '{route}' in this editor")),
    });
    editor.inside(|| {
        assert_eq!(read_bytes("good").unwrap(), vec![1, 2, 3]);
        let error = read_bytes("bad").unwrap_err();
        assert!(matches!(error, DocumentError::InvalidBase64 { .. }), "{error}");
    });
}

#[test]
fn undo_asks_the_editor_and_reports_its_refusal() {
    let refuse = Rc::new(Cell::new(false));
    let refusing = Rc::clone(&refuse);
    let editor = Editor::new(move |route, _| match route {
        api::EDITOR_SESSION_UNDO_UNDO if refusing.get() => Err("Nothing to undo".into()),
        api::EDITOR_SESSION_UNDO_UNDO => Ok(Value::Null),
        _ => Err(format!("No route '{route}' in this editor")),
    });
    editor.inside(|| undo().unwrap());
    assert_eq!(editor.routes(), [api::EDITOR_SESSION_UNDO_UNDO]);

    refuse.set(true);
    let error = editor.inside(|| undo().unwrap_err());
    assert!(
        matches!(
            &error,
            DocumentError::EditorContext(EditorContextError::HostRejected { message, .. })
                if message.contains("Nothing to undo")
        ),
        "{error}"
    );
}
