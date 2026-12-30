use alloc::string::ToString;
use uuid::Uuid;

use super::{NodeId, NodeIdParseError, NodePath, NodePathError};

#[test]
fn node_id_parse_and_display_round_trip_valid_uuid() {
    let uuid = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
    let id = NodeId::new(uuid);
    let formatted = id.to_string();
    assert_eq!(formatted, "12345678-9abc-def0-1234-56789abcdef0");
    assert_eq!(NodeId::parse(&formatted), Ok(id));
    assert_eq!(formatted.parse::<NodeId>(), Ok(id));
    assert_eq!(NodeId::parse("  12345678-9abc-def0-1234-56789abcdef0  "), Ok(id));
}

#[test]
fn node_id_nil_to_string_is_rejected_by_parse_matching_csharp() {
    let nil_text = NodeId::NIL.to_string();
    assert_eq!(nil_text, "");
    assert_eq!(NodeId::parse(&nil_text), Err(NodeIdParseError::Empty));
    assert_eq!(nil_text.parse::<NodeId>(), Err(NodeIdParseError::Empty));

    assert_eq!(NodeId::parse("   "), Err(NodeIdParseError::Empty));
    assert_eq!(
        NodeId::parse("00000000-0000-0000-0000-000000000000"),
        Err(NodeIdParseError::NilUuid)
    );
    assert_eq!(NodeId::parse("not-a-uuid"), Err(NodeIdParseError::InvalidUuid));
}

#[test]
fn this_is_self_with_dot_value() {
    assert_eq!(NodePath::THIS.value(), ".");
    assert!(NodePath::THIS.is_self());
    assert_eq!(NodePath::THIS.to_string(), ".");
    assert_eq!(NodePath::new(".").unwrap(), NodePath::THIS);
    assert!(NodePath::new(".").unwrap().is_self());
}

#[test]
fn valid_paths_preserve_value_and_are_not_self() {
    let single = NodePath::new("Root").unwrap();
    assert_eq!(single.value(), "Root");
    assert_eq!(single.as_ref(), "Root");
    assert!(!single.is_self());

    let nested: NodePath = "Root/Child/Leaf".parse().unwrap();
    assert_eq!(nested.value(), "Root/Child/Leaf");
    assert!(!nested.is_self());
    assert_eq!(nested.to_string(), "Root/Child/Leaf");

    let from_ref = NodePath::try_from("Root/Child").unwrap();
    let from_owned = NodePath::try_from("Root/Child".to_string()).unwrap();
    assert_eq!(from_ref, from_owned);
}

#[test]
fn malformed_paths_are_rejected() {
    assert_eq!(NodePath::new(""), Err(NodePathError::Empty));
    assert_eq!(NodePath::new(" "), Err(NodePathError::Empty));
    assert_eq!(NodePath::new("\t\n"), Err(NodePathError::Empty));

    assert_eq!(NodePath::new("/Root"), Err(NodePathError::LeadingOrTrailingSlash));
    assert_eq!(NodePath::new("Root/"), Err(NodePathError::LeadingOrTrailingSlash));
    assert_eq!(NodePath::new("/"), Err(NodePathError::LeadingOrTrailingSlash));

    assert_eq!(NodePath::new("Root//Child"), Err(NodePathError::EmptySegment));
    assert_eq!(NodePath::new("Root/ /Child"), Err(NodePathError::EmptySegment));

    assert_eq!(NodePath::new("Root/./Child"), Err(NodePathError::EmbeddedSelfSegment));
    assert_eq!(NodePath::new("./Child"), Err(NodePathError::EmbeddedSelfSegment));
    assert_eq!(NodePath::new("Root/."), Err(NodePathError::EmbeddedSelfSegment));
}
