use super::*;

fn transform_descriptor() -> ComponentDescriptor {
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.core.Transform3D").unwrap(),
        "Transform3D",
        "Transform3D",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
        ComponentDimension::Requires3D,
    );
    descriptor.fields.push(FieldDescriptor::new(
        "position",
        "Position",
        FieldType::Vec3,
    ));
    descriptor.fields.push(FieldDescriptor::new(
        "rotation",
        "Rotation",
        FieldType::Quat,
    ));
    descriptor
        .fields
        .push(FieldDescriptor::new("scale", "Scale", FieldType::Vec3));
    descriptor
}

#[test]
fn descriptor_id_is_deterministic_from_key() {
    let key = DescriptorKey::new("acacia.core.Transform3D").unwrap();
    assert_eq!(DescriptorId::from_key(&key), DescriptorId::from_key(&key));
}

#[test]
fn registry_is_idempotent_for_identical_descriptor() {
    let descriptor = transform_descriptor();
    let mut registry = DescriptorRegistry::new();
    assert_eq!(
        registry.register_component(descriptor.clone()).unwrap(),
        RegisterOutcome::Registered
    );
    assert_eq!(
        registry.register_component(descriptor).unwrap(),
        RegisterOutcome::AlreadyRegistered
    );
}

#[test]
fn registry_rejects_same_key_with_different_body() {
    let descriptor = transform_descriptor();
    let mut changed = descriptor.clone();
    changed.display_name = "Moved Transform".to_string();

    let mut registry = DescriptorRegistry::new();
    registry.register_component(descriptor).unwrap();
    assert!(matches!(
        registry.register_component(changed),
        Err(DescriptorError::KeyConflict { .. })
    ));
}

#[test]
fn descriptor_rejects_wrong_id() {
    let mut descriptor = transform_descriptor();
    descriptor.id = DescriptorId::from_key(&DescriptorKey::new("acacia.core.Camera").unwrap());
    assert!(matches!(
        descriptor.validate(),
        Err(DescriptorError::IdMismatch { .. })
    ));
}

#[test]
fn manifest_round_trips_through_json() {
    let mut registry = DescriptorRegistry::new();
    registry.register_component(transform_descriptor()).unwrap();

    let manifest = registry.to_manifest();
    let json = serde_json::to_string_pretty(&manifest).unwrap();
    let decoded: DescriptorManifest = serde_json::from_str(&json).unwrap();
    decoded.validate().unwrap();
    assert_eq!(decoded, manifest);
}

#[test]
fn schema_one_manifest_requires_exact_root_properties() {
    assert!(serde_json::from_str::<DescriptorManifest>(r#"{"schemaVersion":1}"#).is_err());
    assert!(serde_json::from_str::<DescriptorManifest>(
        r#"{"schemaVersion":1,"components":[],"unexpected":true}"#
    )
    .is_err());
}

#[test]
fn schema_one_reference_field_rejects_unknown_properties() {
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(FieldDescriptor::new(
        "target",
        "Target",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: Vec::new(),
            },
        },
    ));
    let manifest = DescriptorManifest {
        schema_version: DescriptorManifest::SCHEMA_V1,
        components: vec![descriptor],
    };
    let mut json = serde_json::to_value(manifest).unwrap();
    json["components"][0]["fields"][3]["ty"]
        .as_object_mut()
        .unwrap()
        .insert("unexpected".to_string(), serde_json::Value::Bool(true));

    assert!(serde_json::from_value::<DescriptorManifest>(json).is_err());
}

#[test]
fn dimension_defaults_to_any() {
    assert_eq!(ComponentDimension::default(), ComponentDimension::Any);
}

#[test]
fn dimension_round_trips_through_json() {
    let descriptor = transform_descriptor();
    assert_eq!(descriptor.dimension, ComponentDimension::Requires3D);

    let json = serde_json::to_string(&descriptor).unwrap();
    let decoded: ComponentDescriptor = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.dimension, ComponentDimension::Requires3D);
}

#[test]
fn descriptor_without_dimension_field_is_rejected() {
    let key = DescriptorKey::new("acacia.core.Name").unwrap();
    let id = key.descriptor_id();
    let json = format!(
        r#"{{
                "id": "{id}",
                "key": "acacia.core.Name",
                "name": "Name",
                "displayName": "Name",
                "category": "core",
                "classification": {{
                    "authoring": true,
                    "runtimeOnly": false,
                    "hidden": false,
                    "serializable": true,
                    "scriptVisible": true
                }}
            }}"#
    );
    assert!(serde_json::from_str::<ComponentDescriptor>(&json).is_err());
}

#[test]
fn typed_component_reference_round_trips_through_json() {
    let component_type =
        DescriptorRef::new(DescriptorKey::new("acacia.render3d.Camera3D").unwrap());
    let field_type = FieldType::ComponentRef {
        component_type: component_type.clone(),
    };

    let json = serde_json::to_string(&field_type).unwrap();
    assert_eq!(
        json,
        format!(
            r#"{{"kind":"componentRef","component_type":{{"id":"{}","key":"acacia.render3d.Camera3D"}}}}"#,
            component_type.id
        )
    );
    assert_eq!(
        serde_json::from_str::<FieldType>(&json).unwrap(),
        field_type
    );
}

#[test]
fn generated_reference_field_type_round_trips_exactly() {
    let enemy_id = xxhash_rust::xxh64::xxh64(b"Game.EnemyTarget", 0);
    let friendly_id = xxhash_rust::xxh64::xxh64(b"Game.FriendlyTarget", 0);
    let json = format!(
        r#"{{"kind":"reference","contract":{{"declared_type":"Game.ITarget","implementers":[{{"full_name":"Game.EnemyTarget","type_id":{enemy_id}}},{{"full_name":"Game.FriendlyTarget","type_id":{friendly_id}}}]}}}}"#
    );

    let field_type: FieldType = serde_json::from_str(&json).unwrap();
    assert_eq!(
        field_type,
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: vec![
                    ReferenceImplementer {
                        full_name: "Game.EnemyTarget".to_string(),
                        type_id: enemy_id,
                    },
                    ReferenceImplementer {
                        full_name: "Game.FriendlyTarget".to_string(),
                        type_id: friendly_id,
                    },
                ],
            },
        }
    );
    assert_eq!(serde_json::to_string(&field_type).unwrap(), json);
}

#[test]
fn reference_contract_implementers_must_be_strictly_ordered() {
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(FieldDescriptor::new(
        "target",
        "Target",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: vec![
                    ReferenceImplementer {
                        full_name: "Game.FriendlyTarget".to_string(),
                        type_id: xxhash_rust::xxh64::xxh64(b"Game.FriendlyTarget", 0),
                    },
                    ReferenceImplementer {
                        full_name: "Game.EnemyTarget".to_string(),
                        type_id: xxhash_rust::xxh64::xxh64(b"Game.EnemyTarget", 0),
                    },
                ],
            },
        },
    ));

    assert!(matches!(
        descriptor.validate(),
        Err(DescriptorError::InvalidReferenceContract { field, .. }) if field == "target"
    ));
}

#[test]
fn reference_contract_order_matches_dotnet_utf16_ordinal_order() {
    let supplementary = "Game.\u{10400}Target";
    let bmp = "Game.\u{fb00}Target";
    assert_eq!(
        crate::field::dotnet_ordinal_compare(supplementary, bmp),
        std::cmp::Ordering::Less
    );
    assert_eq!(
        supplementary.as_bytes().cmp(bmp.as_bytes()),
        std::cmp::Ordering::Greater
    );

    let make_implementer = |full_name: &str| ReferenceImplementer {
        full_name: full_name.to_string(),
        type_id: xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0),
    };
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(FieldDescriptor::new(
        "target",
        "Target",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: vec![make_implementer(supplementary), make_implementer(bmp)],
            },
        },
    ));
    descriptor.validate().unwrap();

    let FieldType::Reference { contract } = &mut descriptor.fields.last_mut().unwrap().ty else {
        panic!("test field must remain a reference contract");
    };
    contract.implementers.reverse();
    assert!(matches!(
        descriptor.validate(),
        Err(DescriptorError::InvalidReferenceContract { field, .. }) if field == "target"
    ));
}

#[test]
fn reference_contract_rejects_malformed_dotted_type_names() {
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(FieldDescriptor::new(
        "target",
        "Target",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.9Invalid".to_string(),
                implementers: Vec::new(),
            },
        },
    ));

    assert!(matches!(
        descriptor.validate(),
        Err(DescriptorError::InvalidReferenceContract { reason, .. })
            if reason.contains("valid dotted type name")
    ));
}

#[test]
fn unsupported_manifest_schema_is_rejected_without_compatibility() {
    let manifest = DescriptorManifest {
        schema_version: u32::MAX,
        components: Vec::new(),
    };

    assert!(matches!(
        manifest.validate(),
        Err(DescriptorError::UnsupportedManifestVersion {
            expected: DescriptorManifest::SCHEMA_V1,
            actual: u32::MAX,
        })
    ));
}
