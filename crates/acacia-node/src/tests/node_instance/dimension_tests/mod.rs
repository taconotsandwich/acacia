use acacia_core::__private::collections::HashSet;

use super::test_support::*;
use super::*;

// ---- Instance-override dimension validation ----

/// A strict [`NodeHeader`] so that source dimension resolution requires the
/// `dimension` key and validates transform agreement.
fn strict_header() -> crate::file::NodeHeader {
    crate::file::NodeHeader {
        id: Uuid::from_u128(0xAB),
        name: "source".to_string(),
        format_version: 1,
        settings: Default::default(),
    }
}

/// A node carrying an explicit `dimension` and the matching (or no)
/// transform table.
fn node_dim(id: u128, name: &str, parent: Option<u128>, dim: &str) -> NodeData {
    let mut n = node(id, name, parent);
    n.dimension = Some(dim.to_string());
    match dim {
        "2d" => {
            n.transform_3d = None;
            n.transform_2d = Some(TransformData2D::default());
        }
        "general" => {
            n.transform_3d = None;
            n.transform_2d = None;
        }
        // "3d": keep the default 3D transform from `node`.
        _ => {}
    }
    n
}

fn structural_added(added: &[NodeData]) -> acacia_binary::Table {
    let values: Vec<acacia_binary::Value> = added
        .iter()
        .map(|n| acacia_binary::to_value(n).unwrap())
        .collect();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "structural".into(),
        acacia_binary::Value::Table(table(&[(
            "added_nodes",
            acacia_binary::Value::Array(values),
        )])),
    );
    override_delta(overrides)
}

/// A `dimension` key in the root override delta is rejected: a node's kind is
/// defined solely by its source file and is not overridable.
#[test]
fn override_dimension_key_rejected_root() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![node_dim(0x10, "Root", None, "3d")],
    };
    let mut inst = instance_of("p", 0xF0);
    let mut overrides = acacia_binary::Table::new();
    overrides.insert("dimension".into(), "general".into());
    inst.overrides = Some(override_delta(overrides));
    let err = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
    assert!(
        matches!(err, NodeError::DimensionNotOverridable { node } if node == inst.id),
        "got {err:?}"
    );
}

/// A `dimension` key in a descendant (`nodes.<uuid>`) override delta is
/// likewise rejected, naming the targeted node.
#[test]
fn override_dimension_key_rejected_descendant() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![
            node_dim(0x10, "Root", None, "3d"),
            node_dim(0x11, "Child", Some(0x10), "3d"),
        ],
    };
    let mut inst = instance_of("p", 0xF0);
    let child_key = Uuid::from_u128(0x11).to_string();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            child_key.as_str(),
            acacia_binary::Value::Table(table(&[("dimension", "2d".into())])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let err = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
    assert!(
        matches!(err, NodeError::DimensionNotOverridable { node } if node == Uuid::from_u128(0x11)),
        "got {err:?}"
    );
}

/// A `transform_3d` override targeting a general descendant is a load error.
#[test]
fn override_transform_on_general_node_rejected() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![
            node_dim(0x10, "Root", None, "3d"),
            node_dim(0x11, "Logic", Some(0x10), "general"),
        ],
    };
    let mut inst = instance_of("p", 0xF0);
    let child_key = Uuid::from_u128(0x11).to_string();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            child_key.as_str(),
            acacia_binary::Value::Table(table(&[(
                "transform_3d",
                acacia_binary::Value::Table(table(&[(
                    "position",
                    acacia_binary::Value::Array(vec![1.0.into(), 2.0.into(), 3.0.into()]),
                )])),
            )])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let err = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
    assert!(
        matches!(
            err,
            NodeError::InvalidTransformOverride { node, ref detail, .. }
                if node == Uuid::from_u128(0x11) && detail == "transform_3d"
        ),
        "got {err:?}"
    );
}

/// A cross-dimension transform override (`transform_3d` on a 2D node) is a
/// load error.
#[test]
fn override_cross_dimension_transform_rejected() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![
            node_dim(0x10, "Root", None, "2d"),
            node_dim(0x11, "Child", Some(0x10), "2d"),
        ],
    };
    let mut inst = instance_of("p", 0xF0);
    let child_key = Uuid::from_u128(0x11).to_string();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            child_key.as_str(),
            acacia_binary::Value::Table(table(&[(
                "transform_3d",
                acacia_binary::Value::Table(table(&[(
                    "position",
                    acacia_binary::Value::Array(vec![1.0.into(), 2.0.into(), 3.0.into()]),
                )])),
            )])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let err = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
    assert!(
        matches!(
            err,
            NodeError::InvalidTransformOverride { ref detail, ref node_kind, .. }
                if detail == "transform_3d" && node_kind == "2d"
        ),
        "got {err:?}"
    );
}

/// A `transform_2d` override on a 2D descendant applies exactly as before.
#[test]
fn override_transform_2d_on_2d_node_applies() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![
            node_dim(0x10, "Root", None, "2d"),
            node_dim(0x11, "Child", Some(0x10), "2d"),
        ],
    };
    let mut inst = instance_of("p", 0xF0);
    inst.dimension = Some("2d".to_string());
    inst.transform_3d = None;
    inst.transform_2d = Some(TransformData2D::default());
    let child_key = Uuid::from_u128(0x11).to_string();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            child_key.as_str(),
            acacia_binary::Value::Table(table(&[(
                "transform_2d",
                acacia_binary::Value::Table(table(&[(
                    "position",
                    acacia_binary::Value::Array(vec![4.0.into(), 5.0.into()]),
                )])),
            )])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let child = result.nodes.iter().find(|n| n.name == "Child").unwrap();
    assert_eq!(child.transform_2d.as_ref().unwrap().position, [4.0, 5.0]);
}

/// A `transform_3d` override on a 3D descendant applies exactly as before.
#[test]
fn override_transform_3d_on_3d_node_applies() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![
            node_dim(0x10, "Root", None, "3d"),
            node_dim(0x11, "Child", Some(0x10), "3d"),
        ],
    };
    let mut inst = instance_of("p", 0xF0);
    let child_key = Uuid::from_u128(0x11).to_string();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            child_key.as_str(),
            acacia_binary::Value::Table(table(&[(
                "transform_3d",
                acacia_binary::Value::Table(table(&[(
                    "position",
                    acacia_binary::Value::Array(vec![7.0.into(), 8.0.into(), 9.0.into()]),
                )])),
            )])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let child = result.nodes.iter().find(|n| n.name == "Child").unwrap();
    assert_eq!(
        child.transform_3d.as_ref().unwrap().position,
        [7.0, 8.0, 9.0]
    );
}

/// An added *general* node under a dimensional (3D) instance root is allowed:
/// a general node's parent may be any kind.
#[test]
fn added_general_under_dimensional_root_ok() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![node_dim(0x10, "Root", None, "3d")],
    };
    let mut inst = instance_of("p", 0xF0);
    let added = node_dim(0x30, "Logic", None, "general");
    inst.overrides = Some(structural_added(&[added]));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let logic = result.nodes.iter().find(|n| n.name == "Logic").unwrap();
    assert_eq!(logic.parent, Some(inst.id));
}

/// An added *dimensional* (3D) node under a general instance root is rejected:
/// a general node's children must all be general.
#[test]
fn added_dimensional_under_general_root_rejected() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![node_dim(0x10, "Root", None, "general")],
    };
    let mut inst = instance_of("p", 0xF0);
    inst.dimension = Some("general".to_string());
    inst.transform_3d = None;
    let added = node_dim(0x30, "Box", None, "3d");
    inst.overrides = Some(structural_added(&[added]));
    let err = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
    assert!(
        matches!(err, NodeError::InvalidDimensionEdge { .. }),
        "got {err:?}"
    );
}

/// An added node of a *different* dimension than a dimensional root is
/// rejected: two dimensional nodes on an edge must share a dimension.
#[test]
fn added_cross_dimension_node_rejected() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![node_dim(0x10, "Root", None, "3d")],
    };
    let mut inst = instance_of("p", 0xF0);
    let added = node_dim(0x30, "Sprite", None, "2d");
    inst.overrides = Some(structural_added(&[added]));
    let err = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
    assert!(
        matches!(err, NodeError::InvalidDimensionEdge { .. }),
        "got {err:?}"
    );
}

/// An added node missing the `dimension` key in an instance file is a load
/// error.
#[test]
fn added_node_missing_dimension_rejected() {
    let source = NodeFile {
        header: strict_header(),
        nodes: vec![node_dim(0x10, "Root", None, "3d")],
    };
    let mut inst = instance_of("p", 0xF0);
    let mut added = node(0x30, "Extra", None);
    added.dimension = None;
    inst.overrides = Some(structural_added(&[added]));
    let err = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
    assert!(
        matches!(err, NodeError::MissingDimension(id) if id == Uuid::from_u128(0x30)),
        "got {err:?}"
    );
}
