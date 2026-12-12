use super::*;

use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, FieldType, ReferenceContract};

fn transform_descriptor() -> ComponentDescriptor {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.core.Transform3D").unwrap(),
        "Transform3D",
        "Transform3D",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
        ComponentDimension::Requires3D,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "position",
        "Position",
        FieldType::Vec3,
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "rotation",
        "Rotation",
        FieldType::Quat,
    ));
    descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("scale", "Scale", FieldType::Vec3));
    descriptor
}

#[test]
fn validate_tolerates_identical_repeated_descriptor() {
    let descriptor = transform_descriptor();
    let manifest = DescriptorManifest {
        schema_version: DescriptorManifest::SCHEMA,
        components: vec![descriptor.clone(), descriptor],
    };
    manifest.validate().unwrap();
}

#[test]
fn validate_rejects_same_key_with_different_body() {
    let descriptor = transform_descriptor();
    let mut changed = descriptor.clone();
    changed.display_name = "Moved Transform".to_string();

    let manifest = DescriptorManifest {
        schema_version: DescriptorManifest::SCHEMA,
        components: vec![descriptor, changed],
    };
    assert!(matches!(manifest.validate(), Err(ManifestError::KeyConflict { .. })));
}

#[test]
fn manifest_round_trips_through_json() {
    let manifest = DescriptorManifest {
        schema_version: DescriptorManifest::SCHEMA,
        components: vec![transform_descriptor()],
    };

    let json = serde_json::to_string_pretty(&manifest).unwrap();
    let decoded: DescriptorManifest = serde_json::from_str(&json).unwrap();
    decoded.validate().unwrap();
    assert_eq!(decoded, manifest);
}

#[test]
fn manifest_manifest_requires_exact_root_properties() {
    assert!(
        serde_json::from_str::<DescriptorManifest>(&format!(
            r#"{{"schemaVersion":{schema}}}"#,
            schema = DescriptorManifest::SCHEMA
        ))
        .is_err()
    );
    assert!(
        serde_json::from_str::<DescriptorManifest>(&format!(
            r#"{{"schemaVersion":{schema},"components":[],"unexpected":true}}"#,
            schema = DescriptorManifest::SCHEMA
        ))
        .is_err()
    );
}

#[test]
fn manifest_reference_field_rejects_unknown_properties() {
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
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
        schema_version: DescriptorManifest::SCHEMA,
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
fn unsupported_manifest_schema_is_rejected_without_compatibility() {
    const UNSUPPORTED: u32 = DescriptorManifest::SCHEMA + 1;
    let manifest = DescriptorManifest {
        schema_version: UNSUPPORTED,
        components: Vec::new(),
    };

    assert!(matches!(
        manifest.validate(),
        Err(ManifestError::UnsupportedVersion {
            expected: DescriptorManifest::SCHEMA,
            actual: UNSUPPORTED,
        })
    ));
}
