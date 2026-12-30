use alloc::boxed::Box;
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
    descriptor
        .fields
        .push(crate::field_descriptor!("position", "Position", FieldType::Vec3,));
    descriptor
        .fields
        .push(crate::field_descriptor!("rotation", "Rotation", FieldType::Quat,));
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
fn descriptor_and_field_ids_are_the_v5_uuids_of_their_keys() {
    let key = DescriptorKey::new("acacia.core.Transform3D").unwrap();
    let id = key.descriptor_id();
    assert_eq!(id.value().to_string(), "2a503123-ff32-5521-8cf3-bd1336776107");
    assert_eq!(id.to_string(), "2a503123-ff32-5521-8cf3-bd1336776107");

    let field = FieldId::from_component_field(&key, "position");
    assert_eq!(field.value().to_string(), "9f87f1d8-c347-5441-9e75-ecc0b8c84c91");
    assert_eq!(field.to_string(), "9f87f1d8-c347-5441-9e75-ecc0b8c84c91");
    assert_eq!(field.to_string().parse::<FieldId>().unwrap(), field);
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
    assert!(matches!(descriptor.validate(), Err(DescriptorError::IdMismatch { .. })));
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
fn a_descriptor_belongs_to_both_roles_unless_it_says_otherwise() {
    assert_eq!(transform_descriptor().role, RoleScope::Any);
}

#[test]
#[cfg(feature = "authoring")]
fn a_descriptor_is_written_with_its_role_only_when_it_has_one() {
    let mut descriptor = transform_descriptor();
    let json = serde_json::to_value(&descriptor).unwrap();
    assert!(json.get("role").is_none(), "{json}");
    assert_eq!(serde_json::from_value::<ComponentDescriptor>(json).unwrap(), descriptor);

    for (role, text) in [(RoleScope::Client, "client"), (RoleScope::Server, "server")] {
        descriptor.role = role;
        let json = serde_json::to_value(&descriptor).unwrap();
        assert_eq!(json["role"], text);
        assert_eq!(serde_json::from_value::<ComponentDescriptor>(json).unwrap(), descriptor);
    }
}

#[test]
fn a_role_scope_includes_a_role_when_it_covers_all_of_it() {
    use RoleScope::{Any, Client, Server};

    assert_eq!(RoleScope::default(), Any);
    for (scope, role, included) in [
        (Any, Any, true),
        (Any, Client, true),
        (Any, Server, true),
        (Client, Any, false),
        (Client, Client, true),
        (Client, Server, false),
        (Server, Any, false),
        (Server, Client, false),
        (Server, Server, true),
    ] {
        assert_eq!(scope.includes(role), included, "{scope:?} includes {role:?}");
    }
}

#[test]
fn role_scopes_are_written_in_lower_case() {
    for (scope, text) in [
        (RoleScope::Any, "any"),
        (RoleScope::Client, "client"),
        (RoleScope::Server, "server"),
    ] {
        assert_eq!(scope.as_str(), text);
        #[cfg(feature = "authoring")]
        assert_eq!(serde_json::to_value(scope).unwrap(), text);
    }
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
    let component_type = DescriptorRef::new(DescriptorKey::new("acacia.render3d.Camera3D").unwrap());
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
    assert_eq!(serde_json::from_str::<FieldType>(&json).unwrap(), field_type);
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
        assert!(!is_canonical_type_name(name), "{name:?} should not be canonical");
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

fn reference_to(declared_type: &str) -> FieldType {
    FieldType::Reference {
        contract: ReferenceContract {
            declared_type: declared_type.to_string(),
            implementers: Vec::new(),
        },
    }
}

#[test]
fn a_reference_is_found_through_arrays_and_tables() {
    assert!(reference_to("Game.ITarget").contains_reference());
    assert!(
        FieldType::Array {
            element: Box::new(reference_to("Game.ITarget")),
        }
        .contains_reference()
    );
    assert!(
        FieldType::Table {
            fields: vec![FieldDescriptor::new("target", reference_to("Game.ITarget"))],
        }
        .contains_reference()
    );
    assert!(
        !FieldType::Array {
            element: Box::new(FieldType::EntityRef),
        }
        .contains_reference()
    );
    assert!(
        !FieldType::Table {
            fields: vec![FieldDescriptor::new("position", FieldType::Vec3)],
        }
        .contains_reference()
    );
}

#[test]
fn reference_contracts_inside_arrays_and_tables_are_checked_under_their_paths() {
    let mut descriptor = transform_descriptor();
    descriptor.fields.push(crate::field_descriptor!(
        "targets",
        "Targets",
        FieldType::Array {
            element: Box::new(reference_to("Game.9Invalid")),
        },
    ));
    assert!(matches!(
        descriptor.validate(),
        Err(DescriptorError::InvalidReferenceContract { field, .. }) if field == "targets[]"
    ));

    let mut descriptor = transform_descriptor();
    descriptor.fields.push(crate::field_descriptor!(
        "aim",
        "Aim",
        FieldType::Table {
            fields: vec![crate::field_descriptor!(
                "target",
                "Target",
                reference_to("Game.9Invalid")
            )],
        },
    ));
    assert!(matches!(
        descriptor.validate(),
        Err(DescriptorError::InvalidReferenceContract { field, .. }) if field == "aim.target"
    ));
}

#[test]
fn project_asset_paths_name_a_file_under_assets() {
    for path in ["assets/icons/transform.png", "assets/my icons/transform.png"] {
        assert_eq!(project_asset_path_error(path), None, "{path:?} refused");
    }
    let padded = "it has padding or control characters";
    let segments = "it must name a file without empty, . or .. segments";
    for (path, reason) in [
        (" assets/icons/transform.png", padded),
        ("assets/icons/\u{a0}transform.png", padded),
        ("assets/icons/transform\t.png", padded),
        ("assets\\icons\\transform.png", "it must use forward slashes"),
        ("icons/transform.png", "it must start with assets/"),
        ("assets//transform.png", segments),
        ("assets/./transform.png", segments),
        ("assets/../transform.png", segments),
    ] {
        assert_eq!(project_asset_path_error(path), Some(reason), "{path:?}");
    }
}

#[test]
fn help_urls_are_absolute_http_with_a_host() {
    for url in [
        "https://example.com",
        "http://localhost:8080/docs",
        "https://example.com/a?b#c",
    ] {
        assert!(is_absolute_http_url(url), "{url:?} refused");
    }
    for url in [
        "example.com",
        "ftp://example.com",
        "https://",
        "https:///docs",
        "https://?query",
        "https://example.com/a b",
    ] {
        assert!(!is_absolute_http_url(url), "{url:?} accepted");
    }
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
    let json = presentation_json("assets/icons/transform.png", "https://example.com/transform");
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
        let error = decoded.validate().unwrap_err();
        assert!(
            matches!(
                &error,
                DescriptorError::InvalidIcon { icon: actual_icon, .. } if actual_icon == icon
            ),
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
        let error = decoded.validate().unwrap_err();
        assert!(
            matches!(
                &error,
                DescriptorError::InvalidHelpUrl { url: actual_url, .. } if actual_url == url
            ),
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
    assert!(matches!(
        invalid.validate(),
        Err(DescriptorError::InvalidIcon {
            icon,
            reason: "unknown editor icon",
            ..
        }) if icon == "editor:unknown"
    ));
}

#[test]
#[cfg(feature = "authoring")]
fn tooltip_field_attribute_packs_text_argument() {
    let attribute = FieldAttribute::tooltip("Half-angle in radians.");
    assert_eq!(attribute.name, "Tooltip");
    assert_eq!(
        attribute.arguments,
        serde_json::json!({ "text": "Half-angle in radians." })
    );
}

#[test]
#[cfg(feature = "authoring")]
fn narrow_integer_field_types_round_trip_at_schema_zero() {
    let key = DescriptorKey::new("acacia.test.NarrowInts").unwrap();
    let json = serde_json::json!({
        "id": key.descriptor_id(),
        "key": key,
        "name": "NarrowInts",
        "displayName": "Narrow Ints",
        "category": "core",
        "dimension": "any",
        "classification": {
            "authoring": true,
            "runtimeOnly": false,
            "hidden": false,
            "serializable": true,
            "scriptVisible": true
        },
        "fields": [
            {
                "name": "SignedByte",
                "displayName": "Signed Byte",
                "ty": { "kind": "i8" },
                "visibility": { "serializable": true, "editorVisible": true, "scriptVisible": true }
            },
            {
                "name": "SignedShort",
                "displayName": "Signed Short",
                "ty": { "kind": "i16" },
                "visibility": { "serializable": true, "editorVisible": true, "scriptVisible": true }
            },
            {
                "name": "UnsignedByte",
                "displayName": "Unsigned Byte",
                "ty": { "kind": "u8" },
                "visibility": { "serializable": true, "editorVisible": true, "scriptVisible": true }
            },
            {
                "name": "UnsignedShort",
                "displayName": "Unsigned Short",
                "ty": { "kind": "u16" },
                "visibility": { "serializable": true, "editorVisible": true, "scriptVisible": true }
            }
        ]
    });

    let descriptor: ComponentDescriptor = serde_json::from_value(json.clone()).unwrap();
    descriptor.validate().unwrap();
    let encoded = serde_json::to_value(&descriptor).unwrap();
    assert_eq!(encoded, json);
}
