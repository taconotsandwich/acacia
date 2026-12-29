use crate::{EditorContext, native::HostRequest};
use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind, routes::api};
use serde_json::json;
use std::rc::Rc;

#[test]
fn editor_context_reports_game_view_key_validation_errors() {
    let context = EditorContext::scoped(
        Rc::new(|request| {
            let HostRequest::Editor { api: route, arguments } = request else {
                panic!("expected an editor request");
            };
            assert_eq!(route, api::EDITOR_WINDOW_GAME_VIEW_SEND_INPUT);
            assert_eq!(arguments, json!({"keys": ["KeyA"]}));
            Err(EditorHostError {
                kind: EditorHostErrorKind::State,
                message: "game view key input failed: unknown keyboard control 'KeyA'".into(),
            })
        }),
        Default::default(),
        None,
    );
    context.with(|| {
        let error = EditorContext::current()
            .unwrap()
            .invoke(api::EDITOR_WINDOW_GAME_VIEW_SEND_INPUT, json!({"keys": ["KeyA"]}))
            .unwrap_err();
        assert!(
            matches!(
                error,
                crate::EditorContextError::HostRejected {
                    kind: EditorHostErrorKind::State,
                    ref message,
                } if message.contains("unknown keyboard control 'KeyA'")
            ),
            "{error}"
        );
    });
}
