use alloc::string::ToString;

use super::{NodePath, NodePathError};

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
