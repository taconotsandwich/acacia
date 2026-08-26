use acacia_node::{parse_node_file, read_node_file};

use super::*;

const BODY_NAME: &str = "ZeroGravityBody";

#[test]
fn positive_zero_gravity_preserves_the_authored_transform_bits() {
    let (mut scope, _) = installed_scope("zero_gravity_body");
    let source_identity = scope.plan().fixture().clone();
    let scenario_root = install_planned_workspace(&mut scope);
    let world_path = scope
        .fixture()
        .unwrap()
        .working_root()
        .join("assets/worlds/main.acacia");
    let authored = parse_node_file(&read_node_file(&world_path).unwrap()).unwrap();
    assert_reviewed_fixture(&authored);
    let authored_transform = project_named_3d_node(&authored, BODY_NAME).unwrap();

    assert_eq!(
        scope.runtime_play().unwrap().installation().clock(),
        InstalledClockControl::FixedSeconds {
            seconds_bits: (1.0_f32 / 60.0).to_bits(),
        },
        "the zero-gravity run must install the exact reviewed 1/60-second timestep"
    );
    let entered = scope.runtime_play_mut().unwrap().enter(&authored).unwrap();
    assert_eq!(entered.frame, 0);
    let stepped = scope.runtime_play_mut().unwrap().step(60).unwrap();
    assert_eq!(stepped.frame, 60);

    let runtime = scope.runtime_play().unwrap().snapshot().unwrap();
    let runtime_transform = project_named_3d_node(&runtime, BODY_NAME).unwrap();
    assert_eq!(
        runtime_transform, authored_transform,
        "a free dynamic body with positive zero gravity and no motion source must preserve \
         its exact authored position, rotation, and scale bits"
    );

    let teardown = scope.teardown().unwrap();
    assert!(teardown.is_success(), "{teardown}");
    assert!(
        !scenario_root.exists(),
        "scenario teardown must remove {}",
        scenario_root.display()
    );
    source_identity.validate_current_source().expect(
        "zero_gravity_body source path, bytes, digests, and permission modes must be unchanged",
    );
}

fn assert_reviewed_fixture(world: &acacia_node::NodeFile) {
    let projection = project_named_3d_node(world, BODY_NAME).unwrap();
    assert_eq!(projection.name(), BODY_NAME);
    assert_eq!(projection.dimension(), "3d");
    assert_eq!(
        projection.transform().position_bits(),
        [2.0_f32.to_bits(), 10.0_f32.to_bits(), (-3.0_f32).to_bits()]
    );
    assert_eq!(
        projection.transform().rotation_bits(),
        [
            0.0_f32.to_bits(),
            1.0_f32.to_bits(),
            0.0_f32.to_bits(),
            0.0_f32.to_bits(),
        ]
    );
    assert_eq!(
        projection.transform().scale_bits(),
        [1.25_f32.to_bits(), 0.75_f32.to_bits(), 2.0_f32.to_bits(),]
    );

    let node = world
        .nodes
        .iter()
        .find(|node| node.name == BODY_NAME.into())
        .unwrap();
    assert!(
        node.scripts.is_empty(),
        "the fixture must have no script motion source"
    );
    assert_eq!(
        node.components
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["Collider3D", "Rigidbody3D"],
        "only the reviewed collider and rigid body components are allowed"
    );
    let rigidbody = node
        .components
        .get("Rigidbody3D")
        .and_then(|value| value.as_table())
        .unwrap();
    assert_eq!(
        rigidbody.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "angular_damping",
            "body_type",
            "ccd_enabled",
            "freeze_position",
            "freeze_rotation",
            "gravity_scale",
            "linear_damping",
        ],
        "the rigid body must not carry an authored velocity, force, or other motion source"
    );
    assert_eq!(
        rigidbody.get("body_type").and_then(|value| value.as_str()),
        Some("Dynamic")
    );
    let gravity_scale = rigidbody
        .get("gravity_scale")
        .and_then(|value| value.as_float())
        .unwrap();
    assert_eq!(
        gravity_scale.to_bits(),
        0.0_f64.to_bits(),
        "gravity_scale must be positive zero, not negative zero"
    );
    for field in ["freeze_position", "freeze_rotation"] {
        let values = rigidbody
            .get(field)
            .and_then(|value| value.as_array())
            .unwrap();
        assert_eq!(values.len(), 3);
        assert!(values.iter().all(|value| value.as_bool() == Some(false)));
    }

    let collider = node
        .components
        .get("Collider3D")
        .and_then(|value| value.as_table())
        .unwrap();
    assert_eq!(
        collider.get("type").and_then(|value| value.as_str()),
        Some("Sphere")
    );
    assert_eq!(
        collider
            .get("radius")
            .and_then(|value| value.as_float())
            .unwrap()
            .to_bits(),
        0.5_f64.to_bits()
    );
}
