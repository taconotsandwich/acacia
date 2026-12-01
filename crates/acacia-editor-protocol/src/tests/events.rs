use super::EditorEventKind;

#[test]
fn wire_names_round_trip() {
    for kind in EditorEventKind::ALL {
        assert_eq!(EditorEventKind::from_wire(kind.as_str()), Some(kind));
        let json = serde_json::to_string(&kind).expect("serialize");
        assert_eq!(json, format!("\"{}\"", kind.as_str()));
        let parsed: EditorEventKind = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, kind);
    }
    assert_eq!(EditorEventKind::from_wire("unknownEvent"), None);
}
