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

#[test]
fn event_kind_bits_are_unique_and_cover_all_mask() {
    let mut combined = 0u32;
    for kind in EditorEventKind::ALL {
        let bit = kind.bit();
        assert_eq!(bit.count_ones(), 1, "{kind:?} bit must be a single bit");
        assert_eq!(combined & bit, 0, "{kind:?} bit must be unique");
        combined |= bit;
    }
    assert_eq!(combined, EditorEventKind::ALL_MASK);
}
