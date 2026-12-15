use std::cell::Cell;

use acacia_script_rs::editor::document::editor_declarations_json;
use serde_json::{Value, json};

use crate::{
    AssetPreviewAnswer, AssetPreviewProvider, AssetPreviewRequest, EditorPluginSession, asset_preview_provider,
};

thread_local! {
    static MADE: Cell<u32> = const { Cell::new(0) };
    static DROPPED: Cell<u32> = const { Cell::new(0) };
}

struct Waves {
    opened: Option<u64>,
}

impl Default for Waves {
    fn default() -> Self {
        MADE.set(MADE.get() + 1);
        Self { opened: None }
    }
}

impl Drop for Waves {
    fn drop(&mut self) {
        DROPPED.set(DROPPED.get() + 1);
    }
}

#[asset_preview_provider(
    "fixture.wave",
    name = "Wave Preview",
    data_types = ["AudioClip"],
    extensions = [".wav"],
    order = 3
)]
impl AssetPreviewProvider for Waves {
    fn open(
        &mut self,
        request: &AssetPreviewRequest,
    ) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        assert_eq!(request.project, "/project");
        assert_eq!(request.asset.path, "assets/kick.acaciadata");
        assert_eq!(request.asset.kind, "acacia.data");
        assert_eq!(request.asset.revision, "abc");
        match request.asset.id.as_str() {
            "fails" => Err("no decoder".into()),
            "panics" => panic!("decoder panicked"),
            _ => {
                assert_eq!(request.asset.data_type.as_deref(), Some("AudioClip"));
                self.opened = Some(request.request);
                Ok(AssetPreviewAnswer::pending(request.request))
            }
        }
    }

    fn poll(&mut self, request: u64) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        match self.opened {
            Some(opened) if opened == request => Ok(AssetPreviewAnswer::ready(request, "Kick", "48 kHz")),
            _ => Err(format!("Nothing is open for {request}").into()),
        }
    }

    fn release(&mut self, request: u64) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.opened == Some(request) {
            self.opened = None;
        }
        Ok(())
    }
}

fn session() -> EditorPluginSession {
    EditorPluginSession::new(|route, _| panic!("A preview called the host: {route}"))
}

fn open(id: &str) -> Value {
    json!({
        "provider": "fixture.wave",
        "request": 7,
        "project": "/project",
        "asset": {
            "id": id,
            "path": "assets/kick.acaciadata",
            "kind": "acacia.data",
            "dataType": "AudioClip",
            "revision": "abc",
        },
    })
}

#[test]
fn a_provider_answers_each_operation_in_the_host_s_terms() {
    let session = session();
    assert_eq!(
        session.call("assetPreviewOpen", &open("kick")).unwrap(),
        json!({ "request": 7, "status": "pending" })
    );
    let request = json!({ "provider": "fixture.wave", "request": 7 });
    assert_eq!(
        session.call("assetPreviewPoll", &request).unwrap(),
        json!({ "request": 7, "status": "ready", "detail": "Kick", "message": "48 kHz" })
    );
    assert_eq!(session.call("assetPreviewRelease", &request).unwrap(), Value::Null);
    assert!(matches!(
        session.call("assetPreviewPoll", &request),
        Err(crate::EditorSessionError::CallbackFailed(error)) if error.to_string() == "Nothing is open for 7"
    ));
    assert!(session.shutdown().is_empty());
}

#[test]
fn a_failing_provider_answers_an_error_and_keeps_working() {
    let session = session();
    assert!(matches!(
        session.call("assetPreviewOpen", &open("fails")),
        Err(crate::EditorSessionError::CallbackFailed(error)) if error.to_string() == "no decoder"
    ));
    assert!(matches!(
        session.call("assetPreviewOpen", &open("panics")),
        Err(crate::EditorSessionError::CallbackPanicked(message)) if message == "decoder panicked"
    ));
    assert!(session.call("assetPreviewOpen", &open("kick")).is_ok());
    assert!(session.shutdown().is_empty());
}

#[test]
fn a_call_a_provider_cannot_answer_is_an_error() {
    let session = session();
    assert!(matches!(
        session.call(
            "assetPreviewOpen",
            &json!({ "provider": "fixture.missing", "request": 1 })
        ),
        Err(crate::EditorSessionError::MissingHandler {
            kind: "asset preview provider",
            id,
        }) if id == "fixture.missing"
    ));
    assert!(matches!(
        session.call("assetPreviewOpen", &json!({ "request": 1 })),
        Err(crate::EditorSessionError::MissingArgument {
            name: "asset preview provider"
        })
    ));
    assert!(matches!(
        session.call("assetPreviewOpen", &json!({ "provider": "fixture.wave", "request": 1 })),
        Err(crate::EditorSessionError::DecodeArguments(_))
    ));
    assert!(matches!(
        session.call("assetPreviewPoll", &json!({ "provider": "fixture.wave" })),
        Err(crate::EditorSessionError::MissingArgument {
            name: "asset preview request"
        })
    ));
    assert!(matches!(
        session.call(
            "assetPreviewUnknown",
            &json!({ "provider": "fixture.wave", "request": 1 })
        ),
        Err(crate::EditorSessionError::UnknownOperation { operation }) if operation == "assetPreviewUnknown"
    ));
    assert!(session.shutdown().is_empty());
}

#[test]
fn the_session_makes_a_provider_once_and_drops_it_as_it_stops() {
    let session = session();
    let (made, dropped) = (MADE.get(), DROPPED.get());
    session.call("assetPreviewOpen", &open("kick")).unwrap();
    session
        .call("assetPreviewPoll", &json!({ "provider": "fixture.wave", "request": 7 }))
        .unwrap();
    assert_eq!((MADE.get(), DROPPED.get()), (made + 1, dropped));
    assert!(session.shutdown().is_empty());
    assert_eq!((MADE.get(), DROPPED.get()), (made + 1, dropped + 1));
    assert!(session.call("assetPreviewOpen", &open("kick")).is_err());
    assert_eq!(MADE.get(), made + 1);
}

#[test]
fn the_attribute_declares_the_data_types_and_extensions() {
    let document: Value = serde_json::from_str(&editor_declarations_json().unwrap()).unwrap();
    let providers = document["assetPreviewProviders"].as_array().unwrap();
    let provider = providers
        .iter()
        .find(|provider| provider["id"] == "fixture.wave")
        .unwrap();
    assert_eq!(
        provider,
        &json!({
            "id": "fixture.wave",
            "displayName": "Wave Preview",
            "extensions": [".wav"],
            "dataTypes": ["AudioClip"],
            "order": 3,
        })
    );
}

#[test]
fn a_provider_that_previews_nothing_is_a_compile_error() {
    trybuild::TestCases::new().compile_fail("tests/fixtures/preview_provider_without_filter.rs");
}

#[test]
fn a_blank_or_padded_data_type_is_a_compile_error() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/fixtures/preview_provider_blank_data_type.rs");
    cases.compile_fail("tests/fixtures/preview_provider_padded_data_type.rs");
}
