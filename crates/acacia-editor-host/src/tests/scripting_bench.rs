use std::any::Any;

use acacia_editor::session::EditorSession;
use acacia_ui_api::{UICommandError, UIDocumentInstanceId};

use super::*;
use crate::editor_services::fixture::services_for_session;
use crate::presentation::{EditorDomOp, PresentationPayload, PresentationUIEvent, bound};

struct DummyEndpoint;

impl PresentationEndpoint for DummyEndpoint {
    fn bind(&self) -> Box<dyn Any> {
        Box::new(())
    }
    fn receive(&self, _payload: PresentationPayload) {}
    fn take(&self) -> Vec<EditorDomOp> {
        Vec::new()
    }
    fn presents(&self, _canvas: Entity) -> bool {
        false
    }
    fn document_instance(&self, _canvas: Entity) -> Option<UIDocumentInstanceId> {
        None
    }
    fn root(&self, _canvas: Entity) -> Option<Entity> {
        None
    }
    fn get_element(&self, _canvas: Entity, _element: Entity) -> bool {
        false
    }
    fn get_element_by_id(&self, _canvas: Entity, _id: &str) -> Option<Entity> {
        None
    }
    fn record_op(&self, _op: EditorDomOp) -> Result<(), UICommandError> {
        Ok(())
    }
    fn take_events(&self, _canvas: Entity) -> Vec<PresentationUIEvent> {
        Vec::new()
    }
}

#[test]
fn bench_helpers_report_idle_services_and_bind_presentation_endpoint() {
    let services = services_for_session(EditorSession::new());
    assert!(!has_pending_work(&services));
    assert_eq!(tick_editor_code(&services), (false, EditorCodeTickSummary::default()));
    assert!(!update_extension_windows(&services, Instant::now()));

    set_presentation_endpoint(&services, Some(Rc::new(DummyEndpoint)));
    {
        let _scope = services.extension_scope();
        assert!(
            bound().is_some(),
            "bound endpoint must be visible inside extension scope"
        );
    }
    set_presentation_endpoint(&services, None);
    {
        let _scope = services.extension_scope();
        assert!(bound().is_none(), "cleared endpoint must unbind");
    }
}
