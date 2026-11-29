use super::*;
use acacia_ecs::World;
use {
    acacia_script_fields::{
        ScriptFieldSnapshot,
        field_map::{FieldBlobEntry, FieldEntry, ReplicationPolicy},
    },
    acacia_scripting_core::script_packet::wire::OwnerKey,
};

fn bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn state() -> ScriptState {
    let mut world = World::new();
    ScriptState {
        entity: world.spawn(),
        metadata: FieldBlobEntry {
            type_id: 1,
            layout_fingerprint: 1,
            network_schema_id: 1,
            blob_size: 16,
            blob_alignment: 4,
            fields: [
                ("Position", 0, ReplicationPolicy::replicated(false, true)),
                ("Predicted", 4, ReplicationPolicy::replicated(true, true)),
                ("Discrete", 8, ReplicationPolicy::replicated(false, false)),
                ("Local", 12, ReplicationPolicy::NONE),
            ]
            .into_iter()
            .map(|(name, ecs_offset, replication)| FieldEntry {
                former_names: Vec::new(),
                type_tag: 0,
                replication,
                ecs_offset,
                name: name.into(),
            })
            .collect(),
            dynamic_fields: vec![],
            default_blob: vec![0; 16],
            dynamic_defaults: vec![],
        },
        owner: OwnerKey::script(1, 1, 1, 1).unwrap(),
        fields: ScriptFieldSnapshot {
            fixed: bytes(&[90.0, 80.0, 70.0, 60.0]),
            dynamic: Default::default(),
        },
        storage_identity: 1,
    }
}

#[test]
fn packed_samples_preserve_discrete_fields_and_exclude_owner_prediction() {
    let mut observer = state();
    assert_eq!(
        observer.interpolation_sample(false).unwrap(),
        bytes(&[90.0, 80.0])
    );
    assert_eq!(observer.interpolation_sample(true).unwrap(), bytes(&[90.0]));
    observer
        .interpolate(&bytes(&[0.0, 10.0]), &bytes(&[20.0, 30.0]), 0.25, false)
        .unwrap();
    assert_eq!(observer.fields.fixed, bytes(&[5.0, 15.0, 70.0, 60.0]));
    let mut owner = state();
    owner
        .interpolate(&bytes(&[0.0]), &bytes(&[20.0]), 0.25, true)
        .unwrap();
    assert_eq!(owner.fields.fixed, bytes(&[5.0, 80.0, 70.0, 60.0]));
    assert!(
        !owner
            .interpolate(&bytes(&[0.0]), &bytes(&[20.0]), 0.25, true)
            .unwrap()
    );
    assert!(owner.interpolate(&[], &bytes(&[20.0]), 0.5, true).is_err());
    assert!(
        owner
            .interpolate(&bytes(&[0.0]), &bytes(&[20.0]), f64::NAN, true)
            .is_err()
    );
}

#[test]
fn floating_scalars_and_vectors_blend_each_lane() {
    for (tag, lanes) in [(0, 1), (8, 2), (9, 3), (10, 4)] {
        let a = bytes(&vec![4.0; lanes]);
        let b = bytes(&vec![12.0; lanes]);
        let mut output = vec![0; lanes * 4];
        blend(tag, &a, &b, 0.25, &mut output);
        assert_eq!(output, bytes(&vec![6.0; lanes]));
    }
    let mut output = [0; 8];
    blend(
        3,
        &4_f64.to_le_bytes(),
        &12_f64.to_le_bytes(),
        0.25,
        &mut output,
    );
    assert_eq!(f64::from_le_bytes(output), 6.0);
}

#[test]
fn quaternions_use_the_shortest_normalized_arc() {
    let a = glam::Quat::IDENTITY;
    let b = -glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let mut output = [0; 16];
    blend(
        11,
        &bytes(&a.to_array()),
        &bytes(&b.to_array()),
        0.5,
        &mut output,
    );
    let result = glam::Quat::from_array(std::array::from_fn(|i| {
        f32::from_le_bytes(output[i * 4..i * 4 + 4].try_into().unwrap())
    }));
    let expected = glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_4);
    assert!((result.length() - 1.0).abs() < 0.00001);
    assert!(result.dot(expected).abs() > 0.99999);
}

#[test]
fn invalid_floating_samples_snap_and_endpoints_keep_exact_bytes() {
    let mut output = [0; 4];
    blend(
        0,
        &f32::NAN.to_le_bytes(),
        &8_f32.to_le_bytes(),
        0.5,
        &mut output,
    );
    assert_eq!(output, 8_f32.to_le_bytes());
    blend(
        0,
        &(-0_f32).to_le_bytes(),
        &8_f32.to_le_bytes(),
        0.0,
        &mut output,
    );
    assert_eq!(output, (-0_f32).to_le_bytes());
    let next = bytes(&glam::Quat::IDENTITY.to_array());
    let mut quaternion = [0; 16];
    blend(11, &[0; 16], &next, 0.5, &mut quaternion);
    assert_eq!(quaternion.as_slice(), next);
}
