use alloc::format;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use super::*;

fn transform_descriptor() -> ComponentDescriptor {
    let mut descriptor = crate::component_descriptor!(
        DescriptorKey::new("acacia.core.Transform3D").unwrap(),
        "Transform3D",
        "Transform3D",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
        ComponentDimension::Requires3D,
    );
    descriptor.fields.push(crate::field_descriptor!(
        "position",
        "Position",
        FieldType::Vec3,
    ));
    descriptor.fields.push(crate::field_descriptor!(
        "rotation",
        "Rotation",
        FieldType::Quat,
    ));
    descriptor
        .fields
        .push(crate::field_descriptor!("scale", "Scale", FieldType::Vec3));
    descriptor
}

#[test]
fn descriptor_id_is_deterministic_from_key() {
    let key = DescriptorKey::new("acacia.core.Transform3D").unwrap();
    assert_eq!(DescriptorId::from_key(&key), DescriptorId::from_key(&key));
}

#[test]
fn descriptor_key_padding_is_ascii_whitespace_only() {
    assert!(matches!(
        DescriptorKey::new(" acacia.core.Transform3D"),
        Err(DescriptorError::KeyWhitespace(_))
    ));
    // A no-break space is not ASCII whitespace, so the whitespace comparison
    // would keep it; the ASCII rule refuses it wherever it sits, padding or not.
    assert!(matches!(
        DescriptorKey::new("\u{a0}acacia.core.Transform3D"),
        Err(DescriptorError::KeyNonAscii(_))
    ));
    assert!(matches!(
        DescriptorKey::new("acacia.core.Transform\u{a0}3D"),
        Err(DescriptorError::KeyNonAscii(_))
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
fn descriptor_groups_name_other_keys() {
    let group = DescriptorKey::new("acacia.core.Transformable").unwrap();
    let descriptor = transform_descriptor().in_group(group.clone());
    assert_eq!(descriptor.groups, vec![DescriptorRef::new(group)]);
    assert!(descriptor.validate().is_ok());

    let own = transform_descriptor();
    let own_key = own.key.clone();
    assert!(matches!(
        own.in_group(own_key).validate(),
        Err(DescriptorError::SelfGroup { .. })
    ));
}

#[cfg(feature = "authoring")]
#[test]
fn descriptor_groups_round_trip_and_are_omitted_when_empty() {
    let descriptor = transform_descriptor();
    let json = serde_json::to_string(&descriptor).unwrap();
    assert!(!json.contains("groups"));

    let grouped = descriptor.in_group(DescriptorKey::new("acacia.core.Transformable").unwrap());
    let json = serde_json::to_string(&grouped).unwrap();
    assert!(json.contains("\"groups\""));
    let decoded: ComponentDescriptor = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, grouped);
}

#[test]
#[cfg(feature = "authoring")]
fn schema_one_reference_field_rejects_unknown_properties() {
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(crate::field_descriptor!(
        "target",
        "Target",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: Vec::new(),
            },
        },
    ));
    let mut json = serde_json::to_value(descriptor).unwrap();
    json["fields"][3]["ty"]
        .as_object_mut()
        .unwrap()
        .insert("unexpected".to_string(), serde_json::Value::Bool(true));

    assert!(serde_json::from_value::<ComponentDescriptor>(json).is_err());
}

#[test]
fn dimension_defaults_to_any() {
    assert_eq!(ComponentDimension::default(), ComponentDimension::Any);
}

#[test]
#[cfg(feature = "authoring")]
fn dimension_round_trips_through_json() {
    let descriptor = transform_descriptor();
    assert_eq!(descriptor.dimension, ComponentDimension::Requires3D);

    let json = serde_json::to_string(&descriptor).unwrap();
    let decoded: ComponentDescriptor = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.dimension, ComponentDimension::Requires3D);
}

#[test]
#[cfg(feature = "authoring")]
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
#[cfg(feature = "authoring")]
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
#[cfg(feature = "authoring")]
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
    descriptor.fields.push(crate::field_descriptor!(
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
        core::cmp::Ordering::Less
    );
    assert_eq!(
        supplementary.as_bytes().cmp(bmp.as_bytes()),
        core::cmp::Ordering::Greater
    );

    let make_implementer = |full_name: &str| ReferenceImplementer {
        full_name: full_name.to_string(),
        type_id: xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0),
    };
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(crate::field_descriptor!(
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
fn canonical_type_names_follow_the_generator_spelling() {
    for name in [
        "Game.Burn",
        "_Game.Burn2",
        "Game.Burn<Game.Fire>",
        "Game.IBox<System.Int32,System.String>",
        "Game.Container<System.Int32>.Payload<System.Collections.Generic.List<System.Int64>>",
        "Game.Burn<System.Int64[]>",
        "Game.Grid[,]",
        "Game.Burn<Game.Fire>[][]",
    ] {
        assert!(is_canonical_type_name(name), "{name} should be canonical");
    }
    for name in [
        "",
        "Game.9Invalid",
        "Game..Burn",
        "Game.Burn.",
        "Game.Burn<>",
        "Game.Burn<Game.Fire",
        "Game.Burn<Game.Fire>>",
        "Game.Burn<Game.Fire,>",
        "Game.Burn<Game.Fire, Game.Ice>",
        "Game.Burn[",
        "Game.Burn[;]",
        "Game.Burn[].Inner",
        "Game.Burn Game.Fire",
    ] {
        assert!(
            !is_canonical_type_name(name),
            "{name:?} should not be canonical"
        );
    }
    let deep = format!("{}A{}", "A<".repeat(65), ">".repeat(65));
    assert!(!is_canonical_type_name(&deep));
    let deepest = format!("{}A{}", "A<".repeat(64), ">".repeat(64));
    assert!(is_canonical_type_name(&deepest));
}

#[test]
fn reference_contract_accepts_closed_generic_type_names() {
    let mut descriptor = transform_descriptor();
    let implementer = "Game.Burn<Game.Fire>";
    descriptor.fields.push(crate::field_descriptor!(
        "effect",
        "Effect",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.IEffect<Game.Fire>".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: implementer.to_string(),
                    type_id: xxhash_rust::xxh64::xxh64(implementer.as_bytes(), 0),
                }],
            },
        },
    ));

    descriptor.validate().unwrap();
}

#[test]
fn reference_contract_rejects_malformed_dotted_type_names() {
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(crate::field_descriptor!(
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
            if reason.contains("is not a canonical type name")
    ));
}

/// `transform_descriptor` as JSON with the presentation fields set.
#[cfg(feature = "authoring")]
fn presentation_json(icon: &str, help_url: &str) -> serde_json::Value {
    let mut json = serde_json::to_value(transform_descriptor()).unwrap();
    json["menuOrder"] = (-5).into();
    json["helpUrl"] = help_url.into();
    json["icon"] = icon.into();
    json["selectionBase"] = true.into();
    json
}

#[test]
#[cfg(feature = "authoring")]
fn descriptor_with_presentation_fields_round_trips() {
    let json = presentation_json(
        "assets/icons/transform.png",
        "https://example.com/transform",
    );
    let decoded: ComponentDescriptor = serde_json::from_value(json.clone()).unwrap();
    decoded.validate().unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), json);

    // Unset, they stay out of the JSON, so manifests written before them are
    // unchanged and still parse.
    let plain = serde_json::to_value(transform_descriptor()).unwrap();
    for key in ["menuOrder", "helpUrl", "icon", "selectionBase"] {
        assert!(plain.get(key).is_none(), "{key} written while unset");
    }
}

#[test]
#[cfg(feature = "authoring")]
fn descriptor_rejects_an_icon_outside_project_assets() {
    for icon in [
        "",
        "icons/transform.png",
        "/assets/icons/transform.png",
        "C:/assets/icons/transform.png",
        "assets",
        "assets/",
        "assets/../secrets.png",
        "assets/./icons/transform.png",
        "assets//transform.png",
        "assets\\icons\\transform.png",
        " assets/icons/transform.png",
        "assets/icons/transform.png\n",
    ] {
        let json = presentation_json(icon, "https://example.com/transform");
        let decoded: ComponentDescriptor = serde_json::from_value(json).unwrap();
        let error = decoded.validate().unwrap_err().to_string();
        assert!(
            error.contains("icon"),
            "{icon:?} accepted or wrong error: {error}"
        );
    }
}

#[test]
#[cfg(feature = "authoring")]
fn descriptor_rejects_a_help_url_that_is_not_absolute_http() {
    for url in [
        "",
        "example.com/transform",
        "/docs/transform",
        "ftp://example.com/transform",
        "file:///docs/transform.html",
        "https://",
        "https:///transform",
        "https://example.com/a b",
        "javascript:alert(1)",
    ] {
        let json = presentation_json("assets/icons/transform.png", url);
        let decoded: ComponentDescriptor = serde_json::from_value(json).unwrap();
        let error = decoded.validate().unwrap_err().to_string();
        assert!(
            error.contains("help URL"),
            "{url:?} accepted or wrong error: {error}"
        );
    }
    let json = presentation_json("assets/icons/transform.png", "http://localhost:8080/docs");
    let decoded: ComponentDescriptor = serde_json::from_value(json).unwrap();
    decoded.validate().unwrap();
}
#[test]
#[cfg(feature = "authoring")]
fn descriptor_accepts_a_named_editor_icon() {
    for icon in EditorIcons::ALL {
        let descriptor = transform_descriptor().with_icon(icon);
        descriptor.validate().unwrap();
        let encoded = serde_json::to_value(&descriptor).unwrap();
        assert_eq!(encoded["icon"], *icon);
        let name = EditorIcons::name(icon).unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-editor-app/assets/ui/icons")
            .join(format!("{name}.png"));
        let png = std::fs::read(path).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[16..24], &[0, 0, 0, 64, 0, 0, 0, 64]);
        assert_eq!(&png[24..26], &[8, 6], "{name} must be 8-bit RGBA");
    }
    let invalid = transform_descriptor().with_icon("editor:unknown");
    assert!(
        invalid
            .validate()
            .unwrap_err()
            .to_string()
            .contains("unknown editor icon")
    );
}
