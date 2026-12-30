use acacia_core::AssetId;

use crate::{
    GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphNodePreviewRequest, GraphSessionId, NodeId, descriptor,
};

#[test]
fn preview_request_payload_and_answer_round_trip_json() {
    let request = GraphNodePreviewRequest {
        session: GraphSessionId::new(),
        asset_id: AssetId::new(),
        node: NodeId::new(),
        node_kind: descriptor("test.preview.node.noise").unwrap(),
    };
    let encoded_req = serde_json::to_value(&request).unwrap();
    let decoded_req: GraphNodePreviewRequest = serde_json::from_value(encoded_req).unwrap();
    assert_eq!(decoded_req, request);

    let node = request.node;
    let payloads = [
        GraphNodePreviewPayload::Pending,
        GraphNodePreviewPayload::Rgba8 {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 255, 0, 255],
        },
        GraphNodePreviewPayload::Summary {
            text: "Noise".to_string(),
            detail: "3 octaves".to_string(),
        },
        GraphNodePreviewPayload::Unavailable,
        GraphNodePreviewPayload::Failed {
            message: "shader compilation failed".to_string(),
        },
    ];
    for payload in payloads {
        let answer = GraphNodePreviewAnswer { node, payload };
        let encoded = serde_json::to_value(&answer).unwrap();
        let decoded: GraphNodePreviewAnswer = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, answer);
    }

    let failed = serde_json::to_value(GraphNodePreviewAnswer {
        node,
        payload: GraphNodePreviewPayload::Failed {
            message: "shader compilation failed".to_string(),
        },
    })
    .unwrap();
    assert_eq!(failed["payload"]["kind"], "failed");
    assert_eq!(failed["payload"]["message"], "shader compilation failed");
}
