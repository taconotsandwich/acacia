use std::time::Duration;

use acacia_ecs::GlobalTransform3D;
use acacia_node::{NodeData, NodeFile, NodeHeader, TransformData2D, TransformData3D};
use glam::{Quat, Vec3};
use uuid::Uuid;

/// How long a test's capture may take before it fails as hung. Every test in
/// the process draws on the one shared device, so a capture's readback also
/// waits behind the work other running tests submitted; this bounds a hang,
/// not the cost of a frame.
pub const TEST_CAPTURE_TIMEOUT: Duration = Duration::from_secs(60);

pub fn at(position: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

pub fn test_world(nodes: Vec<NodeData>) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes,
    }
}

pub fn node_2d(id: Uuid, position: [f32; 2]) -> NodeData {
    NodeData {
        id,
        name: "Node2D".into(),
        order: 0,
        parent: None,
        dimension: Some("2d".into()),
        transform_3d: None,
        transform_2d: Some(TransformData2D {
            position,
            rotation: 0.0,
            scale: [1.0, 1.0],
        }),
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

pub fn node_3d(id: Uuid, position: [f32; 3]) -> NodeData {
    NodeData {
        id,
        name: "Node3D".into(),
        order: 0,
        parent: None,
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}
