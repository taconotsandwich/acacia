fn assert_load_rejected_without_spawning(toml: &str) {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world_2d();
    assert!(load_node(&mut world, &registry, toml).is_err());
    assert_eq!(world.alive_count(), 0);
}

/// A strict file with general/2D/3D nodes loads with the authoritative marker
/// taken from the `dimension` key, and each node carries exactly the
/// transform components its kind dictates: 3D -> LocalTransform3D only, 2D ->
/// LocalTransform2D only, general -> none. The dimensions can't be mixed in
/// one file under the strict edge rule, so they load from separate files.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn dimension_key_is_authoritative_and_sets_components() {
    use acacia_ecs::transform2d::LocalTransform2D as Lt2;

    let registry = NodeComponentRegistry::new();
    let mut world = setup_world_2d();

    let toml_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a1"
name = "StrictThree"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Root3D"
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
    let toml_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a2"
name = "StrictTwo"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b2"
name = "Root2D"
dimension = "2d"

[node.transform_2d]
position = [4.0, 5.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
    let toml_general = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a3"
name = "StrictGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b3"
name = "RootGeneral"
dimension = "general"
"#;

    load_node(&mut world, &registry, toml_3d).unwrap();
    load_node(&mut world, &registry, toml_2d).unwrap();
    load_node(&mut world, &registry, toml_general).unwrap();

    let node_3d = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b1").unwrap())
        .unwrap();
    let node_2d = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b2").unwrap())
        .unwrap();
    let node_general = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b3").unwrap())
        .unwrap();

    assert_eq!(
        crate::plugin::node_dimension(&world, node_3d),
        Some(NodeDimension::D3)
    );
    assert!(world.get_component::<LocalTransform3D>(node_3d).is_some());
    assert!(world.get_component::<Lt2>(node_3d).is_none());

    assert_eq!(
        crate::plugin::node_dimension(&world, node_2d),
        Some(NodeDimension::D2)
    );
    assert!(world.get_component::<Lt2>(node_2d).is_some());
    assert!(world.get_component::<LocalTransform3D>(node_2d).is_none());

    // A general node carries no transform component of any kind.
    assert_eq!(
        crate::plugin::node_dimension(&world, node_general),
        Some(NodeDimension::General)
    );
    assert!(world
        .get_component::<LocalTransform3D>(node_general)
        .is_none());
    assert!(world.get_component::<Lt2>(node_general).is_none());
}

/// A node missing the required `dimension` key is a parse error naming
/// the node.
#[cfg(feature = "dimension-3d")]
#[test]
fn missing_dimension_rejected() {
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c1"
name = "StrictNoDim"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d1"
name = "Root"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
    let result = parse_node_file(toml);
    assert!(
        matches!(
            result,
            Err(NodeError::MissingDimension(id))
                if id == Uuid::parse_str("00000000-0000-0000-0000-0000000000d1").unwrap()
        ),
        "expected MissingDimension, got {:?}",
        result
    );
    assert_load_rejected_without_spawning(toml);
}

/// An unknown `dimension` string is rejected loudly rather than silently
/// mishandled.
#[test]
fn unknown_dimension_string_rejected() {
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c2"
name = "StrictBadDim"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d2"
name = "Root"
dimension = "invalid"
"#;
    let result = parse_node_file(toml);
    assert!(
        matches!(
            result,
            Err(NodeError::UnknownDimension { ref value, .. }) if value == "invalid"
        ),
        "expected UnknownDimension, got {:?}",
        result
    );
    assert_load_rejected_without_spawning(toml);
}

/// An unknown `format_version` (above the maximum this build understands) is
/// rejected with a clear error.
#[test]
fn unknown_format_version_rejected() {
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c3"
name = "V99"
format_version = 99

[[node]]
id = "00000000-0000-0000-0000-0000000000d3"
name = "Root"
dimension = "3d"
"#;
    let result = parse_node_file(toml);
    assert!(
        matches!(result, Err(NodeError::UnknownFormatVersion(99))),
        "expected UnknownFormatVersion(99), got {:?}",
        result
    );
    assert_load_rejected_without_spawning(toml);
}

/// Each dimension/transform-key disagreement is a parse error:
/// 3d-with-transform_2d, 2d-with-transform_3d, general-with-transform_3d,
/// general-with-transform_2d.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn dimension_transform_disagreement_rejected() {
    let cases = [
            // dimension key, transform table block
            (
                "3d",
                "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
            ),
            (
                "2d",
                "[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
            ),
            (
                "general",
                "[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
            ),
            (
                "general",
                "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
            ),
        ];

    for (dim, transform_block) in cases {
        let toml = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c4"
name = "StrictMismatch"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d4"
name = "Root"
dimension = "{dim}"

{transform_block}"#
        );
        let result = parse_node_file(&toml);
        assert!(
            matches!(result, Err(NodeError::DimensionTransformMismatch { .. })),
            "dimension={dim:?} with mismatched transform should be rejected, got {:?}",
            result
        );
        assert_load_rejected_without_spawning(&toml);
    }
}

/// Strict edge rules at load: a 2D node under a 3D parent, a 3D node
/// under a 2D parent, and a dimensional (3D) node under a general parent are
/// all rejected with `InvalidDimensionEdge`.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn strict_edge_violations_rejected() {
    // 2D under 3D.
    let toml_2d_under_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e1"
name = "Edge2DUnder3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f1"
name = "Parent3D"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-0000000000f2"
name = "Child2D"
parent = "00000000-0000-0000-0000-0000000000f1"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;

    // 3D under 2D.
    let toml_3d_under_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e2"
name = "Edge3DUnder2D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f3"
name = "Parent2D"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-0000000000f4"
name = "Child3D"
parent = "00000000-0000-0000-0000-0000000000f3"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    // Dimensional (3D) under general.
    let toml_3d_under_general = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e3"
name = "Edge3DUnderGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f5"
name = "ParentGeneral"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-0000000000f6"
name = "Child3D"
parent = "00000000-0000-0000-0000-0000000000f5"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    for toml in [toml_2d_under_3d, toml_3d_under_2d, toml_3d_under_general] {
        let result = parse_node_file(toml);
        assert!(
            matches!(result, Err(NodeError::InvalidDimensionEdge { .. })),
            "expected InvalidDimensionEdge, got {:?}",
            result
        );
        assert_load_rejected_without_spawning(toml);
    }
}

/// Strict edge rules at load: a general node under a dimensional parent
/// and a general node under a general parent both load cleanly (a general
/// node's parent may be any kind).
#[cfg(feature = "dimension-3d")]
#[test]
fn general_under_any_parent_allowed() {
    let registry = NodeComponentRegistry::new();

    // General under 3D.
    let toml_general_under_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000e10"
name = "GeneralUnder3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000f10"
name = "Parent3D"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000f11"
name = "ChildGeneral"
parent = "00000000-0000-0000-0000-000000000f10"
dimension = "general"
"#;

    // General under general.
    let toml_general_under_general = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000e20"
name = "GeneralUnderGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000f20"
name = "RootGeneral"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-000000000f21"
name = "ChildGeneral"
parent = "00000000-0000-0000-0000-000000000f20"
dimension = "general"
"#;

    let mut world = setup_world();
    load_node(&mut world, &registry, toml_general_under_3d).expect("general under 3D must load");
    let child_general = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f11").unwrap())
        .unwrap();
    assert_eq!(
        crate::plugin::node_dimension(&world, child_general),
        Some(NodeDimension::General)
    );
    assert!(world
        .get_component::<LocalTransform3D>(child_general)
        .is_none());

    let mut world2 = setup_world();
    load_node(&mut world2, &registry, toml_general_under_general)
        .expect("general under general must load");
    let root_general = world2
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f20").unwrap())
        .unwrap();
    let child_general = world2
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f21").unwrap())
        .unwrap();
    assert_eq!(
        crate::plugin::node_dimension(&world2, root_general),
        Some(NodeDimension::General)
    );
    assert_eq!(
        crate::plugin::node_dimension(&world2, child_general),
        Some(NodeDimension::General)
    );
}

/// Root placement (`root_transform`) on a general-rooted asset is an explicit
/// error: a general node has no transform to place.
#[cfg(feature = "dimension-3d")]
#[test]
fn instantiate_root_transform_on_general_root_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "GeneralRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000ba"
name = "Root"
dimension = "general"
"#;
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml,
        Some(NodeRootPlacement::D3(LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        })),
    );
    assert!(
        matches!(
            result,
            Err(NodeError::InvalidRootPlacement { ref root_kind, .. }) if root_kind == "general"
        ),
        "expected InvalidRootPlacement(general), got {:?}",
        result
    );
    assert_eq!(world.alive_count(), 0);
}

/// Root placement on a 2D-rooted asset is now an explicit error rather than a
/// silent ignore (a 2D placement override is future work, not a silent miss).
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn instantiate_root_transform_on_2d_root_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world_2d();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000ab"
name = "TwoDRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bb"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml,
        Some(NodeRootPlacement::D3(LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        })),
    );
    assert!(
        matches!(
            result,
            Err(NodeError::InvalidRootPlacement { ref root_kind, .. }) if root_kind == "2d"
        ),
        "expected InvalidRootPlacement(2d), got {:?}",
        result
    );
    assert_eq!(world.alive_count(), 0);
}

/// Root placement on a 3D-rooted asset keeps working: the override replaces
/// the root's authored position.
#[cfg(feature = "dimension-3d")]
#[test]
fn instantiate_root_transform_on_3d_root_applies() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000ac"
name = "ThreeDRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bc"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml,
        Some(NodeRootPlacement::D3(LocalTransform3D {
            position: Vec3::new(5.0, 6.0, 7.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        })),
    )
    .expect("3D-rooted asset accepts a root_transform override");
    let root = result.root_entities[0];
    let transform = world.get_component::<LocalTransform3D>(root).unwrap();
    assert_eq!(transform.position, Vec3::new(5.0, 6.0, 7.0));
}
