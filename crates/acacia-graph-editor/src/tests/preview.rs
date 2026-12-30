use std::sync::Arc;

use acacia_core::AssetId;
use acacia_graph::{
    GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRequest, GraphSessionId,
    NodeId, descriptor,
};

use super::*;

struct EchoPreviewProvider {
    domain: String,
    tag: String,
}

impl GraphNodePreviewProvider for EchoPreviewProvider {
    fn graph_domain(&self) -> &str {
        &self.domain
    }

    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        GraphNodePreviewAnswer {
            node: request.node,
            payload: GraphNodePreviewPayload::Summary {
                text: self.tag.clone(),
                detail: request.node_kind.key.to_string(),
            },
        }
    }
}

#[test]
fn preview_registry_registers_overrides_removes_and_clears() {
    let mut registry = GraphNodePreviewRegistry::new();
    assert!(registry.is_empty());

    let first = Arc::new(EchoPreviewProvider {
        domain: "test.preview.domain".to_string(),
        tag: "first".to_string(),
    });
    assert!(!registry.register(first));
    assert_eq!(registry.len(), 1);
    assert!(registry.has_provider("test.preview.domain"));

    let request = GraphNodePreviewRequest {
        session: GraphSessionId::new(),
        asset_id: AssetId::new(),
        node: NodeId::new(),
        node_kind: descriptor("test.preview.node.noise").unwrap(),
    };
    let evaluation = registry.evaluate("test.preview.domain", &request).unwrap();
    assert_eq!(
        evaluation.answer.payload,
        GraphNodePreviewPayload::Summary {
            text: "first".to_string(),
            detail: "test.preview.node.noise".to_string(),
        }
    );
    assert!(evaluation.detail.is_none());

    let replacement = Arc::new(EchoPreviewProvider {
        domain: "test.preview.domain".to_string(),
        tag: "second".to_string(),
    });
    assert!(registry.register(replacement));
    let replaced_evaluation = registry.evaluate("test.preview.domain", &request).unwrap();
    assert_eq!(
        replaced_evaluation.answer.payload,
        GraphNodePreviewPayload::Summary {
            text: "second".to_string(),
            detail: "test.preview.node.noise".to_string(),
        }
    );

    assert!(registry.remove("test.preview.domain"));
    assert!(!registry.has_provider("test.preview.domain"));
    assert!(registry.is_empty());

    registry.register(Arc::new(EchoPreviewProvider {
        domain: "test.preview.other".to_string(),
        tag: "other".to_string(),
    }));
    registry.clear();
    assert!(registry.is_empty());
}
