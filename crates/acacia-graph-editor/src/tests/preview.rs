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
    assert!(registry.register(first).is_none());
    assert_eq!(registry.len(), 1);

    let request = GraphNodePreviewRequest {
        session: GraphSessionId::new(),
        asset_id: AssetId::new(),
        node: NodeId::new(),
        node_kind: descriptor("test.preview.node.noise").unwrap(),
    };
    let answer = registry
        .provider_for_domain("test.preview.domain")
        .unwrap()
        .preview(&request);
    assert_eq!(
        answer.payload,
        GraphNodePreviewPayload::Summary {
            text: "first".to_string(),
            detail: "test.preview.node.noise".to_string(),
        }
    );

    let replacement = Arc::new(EchoPreviewProvider {
        domain: "test.preview.domain".to_string(),
        tag: "second".to_string(),
    });
    assert!(registry.register(replacement).is_some());
    let replaced_answer = registry
        .provider_for_domain("test.preview.domain")
        .unwrap()
        .preview(&request);
    assert_eq!(
        replaced_answer.payload,
        GraphNodePreviewPayload::Summary {
            text: "second".to_string(),
            detail: "test.preview.node.noise".to_string(),
        }
    );

    assert!(registry.remove("test.preview.domain").is_some());
    assert!(registry.provider_for_domain("test.preview.domain").is_none());
    assert!(registry.is_empty());

    registry.register(Arc::new(EchoPreviewProvider {
        domain: "test.preview.other".to_string(),
        tag: "other".to_string(),
    }));
    registry.clear();
    assert!(registry.is_empty());
}
