
use super::*;

const BASE: Rect = Rect {
    left: 0.0,
    top: 0.0,
    width: 20.0,
    height: 20.0,
};

#[test]
fn independent_oracle_uses_z_index_before_source_order() {
    let nodes = [
        SemanticNode {
            id: "high",
            rect: BASE,
            z_index: 10,
            enabled: true,
            focusable: false,
            ancestor_clip: None,
        },
        SemanticNode {
            id: "later-low",
            rect: BASE,
            z_index: 0,
            enabled: true,
            focusable: false,
            ancestor_clip: None,
        },
    ];
    assert_eq!(physical_recipient(&nodes, [5.0, 5.0]), Some("high"));
}

#[test]
fn independent_oracle_blocks_activation_on_disabled_recipient() {
    let nodes = [SemanticNode {
        id: "disabled",
        rect: BASE,
        z_index: 0,
        enabled: false,
        focusable: true,
        ancestor_clip: None,
    }];
    assert_eq!(physical_recipient(&nodes, [5.0, 5.0]), Some("disabled"));
    assert_eq!(activation_recipient(&nodes, [5.0, 5.0]), None);
    assert_eq!(focus_recipient(&nodes, [5.0, 5.0]), None);
}

#[test]
fn independent_oracle_applies_ancestor_clip() {
    let nodes = [SemanticNode {
        id: "overflowing-child",
        rect: Rect {
            left: 10.0,
            top: 0.0,
            width: 20.0,
            height: 20.0,
        },
        z_index: 1,
        enabled: true,
        focusable: false,
        ancestor_clip: Some(BASE),
    }];
    assert_eq!(physical_recipient(&nodes, [25.0, 5.0]), None);
}

#[test]
fn independent_oracle_focuses_only_focusable_recipient() {
    let nodes = [SemanticNode {
        id: "plain",
        rect: BASE,
        z_index: 0,
        enabled: true,
        focusable: false,
        ancestor_clip: None,
    }];
    assert_eq!(activation_recipient(&nodes, [5.0, 5.0]), Some("plain"));
    assert_eq!(focus_recipient(&nodes, [5.0, 5.0]), None);
}
