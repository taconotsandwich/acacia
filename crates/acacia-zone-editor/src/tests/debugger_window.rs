use super::*;

#[test]
fn parse_inspection_report_decodes_base64_payload() {
    let report = ZoneQueryDebugReport {
        source_kind: super::super::report::ZoneDebugSourceKind::RuntimePlay,
        dimension: ZoneDebugDimension::ThreeD,
        point: [1.0, 2.0, 3.0],
        layers: 0x3,
        snapshot_revision_2d: 0,
        snapshot_revision_3d: 7,
        active_snapshot_revision: 7,
        zone_count_2d: 0,
        zone_count_3d: 2,
        schema_count: 1,
        schema_revision: 9,
        anchors: Vec::new(),
        selected_anchor: None,
        types: Vec::new(),
        diagnostics: Vec::new(),
    };
    let encoded = encode_base64(&serde_json::to_vec(&report).unwrap());
    let response = json!({
        "status": "ok",
        "records": [{ "payload": encoded }],
    });
    assert_eq!(parse_inspection_report(&response), Some(report));
}
