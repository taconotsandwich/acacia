use super::*;
use acacia_script_manifest::{FieldContainer, SCRIPT_ABI_REVISION};

fn document(kind: &str) -> ScriptManifestJson {
    ScriptManifestJson {
        schema: acacia_script_manifest::SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: SCRIPT_ABI_REVISION,
        scripts: Vec::new(),
        data: vec![DataJson {
            name: "Project.Art.Palette".into(),
            type_id: 17,
            size: 8,
            align: 8,
            fields: vec![FieldJson {
                name: "textures".into(),
                kind: kind.into(),
                container: FieldContainer::List,
                asset_type: Some("acacia.image.texture".into()),
                default: Some(serde_json::json!(["texture-id"])),
                attributes: Vec::new(),
                former_names: Vec::new(),
                fields: Vec::new(),
                variants: Vec::new(),
            }],
        }],
        zone_schemas: Vec::new(),
    }
}

#[test]
fn published_data_keeps_asset_types_lists_and_defaults() {
    let output = tempfile::tempdir().unwrap();
    write_documents(&[document("asset_ref")], output.path()).unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output.path().join(NATIVE_DATA_MANIFEST_FILE)).unwrap()).unwrap();
    let field = &json["types"][0]["fields"][0];
    assert_eq!(json["types"][0]["name"], "Palette");
    assert_eq!(json["types"][0]["fullName"], "Project.Art.Palette");
    assert_eq!(field["ty"]["kind"], "array");
    assert_eq!(field["ty"]["element"]["kind"], "assetRef");
    assert_eq!(field["ty"]["element"]["asset_type"]["key"], "acacia.image.texture");
    assert_eq!(field["defaultValue"], serde_json::json!(["texture-id"]));
}

#[test]
fn invalid_data_keeps_both_previous_manifests() {
    let output = tempfile::tempdir().unwrap();
    for file in [NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE] {
        std::fs::write(output.path().join(file), "previous metadata").unwrap();
    }
    let error = write_documents(&[document("unknown")], output.path()).unwrap_err();
    assert!(
        matches!(
            &error,
            NativeManifestError::UnknownFieldKind { owner, field, kind }
                if owner == "Project.Art.Palette" && field == "textures" && kind == "unknown"
        ),
        "{error}"
    );
    for file in [NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE] {
        assert_eq!(
            std::fs::read_to_string(output.path().join(file)).unwrap(),
            "previous metadata"
        );
    }
}

fn mover() -> ScriptJson {
    ScriptJson {
        name: "project::Mover".into(),
        type_id: 31,
        callback_mask: 1,
        execution_order: 0,
        size: 4,
        align: 4,
        component_reads: Vec::new(),
        component_writes: Vec::new(),
        resource_reads: Vec::new(),
        resource_writes: Vec::new(),
        event_reads: Vec::new(),
        fields: vec![FieldJson {
            name: "speed".into(),
            kind: "f32".into(),
            container: FieldContainer::Single,
            asset_type: None,
            default: Some(serde_json::json!(2.0)),
            attributes: Vec::new(),
            former_names: Vec::new(),
            fields: Vec::new(),
            variants: Vec::new(),
        }],
        layout_claims: Vec::new(),
        menu: None,
        menu_order: 0,
        hide_in_menu: false,
        help_url: None,
        icon: None,
        selection_base: false,
        requires: Vec::new(),
        former_names: Vec::new(),
    }
}

/// The entry the native behavior manifest publishes for `script`.
fn behavior_entry(script: ScriptJson) -> Result<serde_json::Value, NativeManifestError> {
    let output = tempfile::tempdir().unwrap();
    write_behavior(&[script], output.path())?;
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output.path().join(NATIVE_BEHAVIOR_MANIFEST_FILE)).unwrap()).unwrap();
    Ok(json["behaviors"][0].take())
}

/// The descriptor the native behavior manifest publishes for `script`.
fn behavior_descriptor(script: ScriptJson) -> Result<serde_json::Value, NativeManifestError> {
    Ok(behavior_entry(script)?["descriptor"].take())
}

#[test]
fn native_script_entry_keeps_its_former_names() {
    let mut script = mover();
    script.former_names = vec!["project::Walker".into(), "old_project::Mover".into()];
    assert_eq!(
        behavior_entry(script).unwrap()["formerNames"],
        serde_json::json!(["project::Walker", "old_project::Mover"])
    );
    assert!(
        behavior_entry(mover()).unwrap().get("formerNames").is_none(),
        "a script without former names writes none"
    );
}

#[test]
fn native_script_entry_carries_its_classification() {
    let descriptor = &behavior_descriptor(mover()).unwrap();
    assert_eq!(
        descriptor["classification"],
        serde_json::json!({
            "authoring": true,
            "runtimeOnly": false,
            "hidden": false,
            "serializable": true,
            "scriptVisible": true,
        })
    );
    assert_eq!(descriptor["key"], "script://Rust/project::Mover");
    assert_eq!(descriptor["displayName"], "Mover");
    assert_eq!(descriptor["category"], "scripting");
    assert_eq!(descriptor["dimension"], "any");
    assert_eq!(descriptor["fields"][0]["name"], "speed");
    let parsed: acacia_api_desc::ComponentDescriptor = serde_json::from_value(descriptor.clone()).unwrap();
    parsed.validate().unwrap();
}

#[test]
fn native_script_field_keeps_its_former_names() {
    let mut script = mover();
    script.fields[0].former_names = vec!["velocity".into(), "pace".into()];
    let descriptor = behavior_descriptor(script).unwrap();
    assert_eq!(
        descriptor["fields"][0]["formerNames"],
        serde_json::json!(["velocity", "pace"])
    );
    assert!(
        behavior_descriptor(mover()).unwrap()["fields"][0]
            .get("formerNames")
            .is_none(),
        "a field without former names writes none"
    );
}

#[test]
fn native_script_requires_lowers_to_required_descriptors() {
    let descriptor = behavior_descriptor(ScriptJson {
        requires: vec!["project::Armor".into(), "NavMeshAgent3D".into(), "Listener".into()],
        ..mover()
    })
    .unwrap();
    let keys = descriptor["required"]
        .as_array()
        .expect("a script that requires something lists it")
        .iter()
        .map(|required| required["key"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            "script://Rust/project::Armor",
            "acacia.navigation3d.NavMeshAgent3D",
            "acacia.component.Listener",
        ]
    );
    assert!(behavior_descriptor(mover()).unwrap().get("required").is_none());

    for name in ["", "Bad Name", "acacia.core.Transform3D", "9Lives"] {
        let error = behavior_descriptor(ScriptJson {
            requires: vec![name.into()],
            ..mover()
        })
        .unwrap_err();
        assert!(
            matches!(
                &error,
                NativeManifestError::InvalidRequiredComponent { required, .. } if required == name
            ),
            "{name:?}: {error}"
        );
    }
}

#[test]
fn native_script_help_url_and_icon_reach_the_descriptor() {
    let shown = behavior_descriptor(ScriptJson {
        help_url: Some("https://docs.example.com/mover".into()),
        icon: Some("assets/icons/mover.png".into()),
        ..mover()
    })
    .unwrap();
    assert_eq!(shown["helpUrl"], "https://docs.example.com/mover");
    assert_eq!(shown["icon"], "assets/icons/mover.png");
    let plain = behavior_descriptor(mover()).unwrap();
    assert!(plain.get("helpUrl").is_none());
    assert_eq!(plain["icon"], acacia_api_desc::EditorIcons::SCRIPT);

    let error = behavior_descriptor(ScriptJson {
        help_url: Some("docs/mover".into()),
        ..mover()
    })
    .unwrap_err();
    assert!(
        matches!(&error, NativeManifestError::InvalidDescriptor { script, .. } if script == "project::Mover"),
        "{error}"
    );
    let error = behavior_descriptor(ScriptJson {
        icon: Some("icons/mover.png".into()),
        ..mover()
    })
    .unwrap_err();
    assert!(
        matches!(
            &error,
            NativeManifestError::InvalidDescriptor {
                script,
                source: acacia_api_desc::DescriptorError::InvalidIcon { icon, reason, .. },
            } if script == "project::Mover" && icon == "icons/mover.png" && *reason == "it must start with assets/"
        ),
        "{error}"
    );
}

#[test]
fn native_script_selection_base_reaches_the_descriptor() {
    let base = behavior_descriptor(ScriptJson {
        selection_base: true,
        ..mover()
    })
    .unwrap();
    assert_eq!(base["selectionBase"], true);
    let plain = behavior_descriptor(mover()).unwrap();
    assert!(plain.get("selectionBase").is_none());
}

#[test]
fn native_script_menu_path_lowers_to_category_and_name() {
    let placed = behavior_descriptor(ScriptJson {
        menu: Some("Gameplay/Movement/Walker".into()),
        menu_order: -3,
        ..mover()
    })
    .unwrap();
    assert_eq!(placed["category"], serde_json::json!({ "custom": "Gameplay/Movement" }));
    assert_eq!(placed["displayName"], "Walker");
    assert_eq!(placed["name"], "Mover");
    assert_eq!(placed["menuOrder"], -3);

    let single = behavior_descriptor(ScriptJson {
        menu: Some("Walker".into()),
        ..mover()
    })
    .unwrap();
    assert_eq!(single["category"], "scripting");
    assert_eq!(single["displayName"], "Walker");
    assert!(single.get("menuOrder").is_none());

    let hidden = behavior_descriptor(ScriptJson {
        hide_in_menu: true,
        ..mover()
    })
    .unwrap();
    assert_eq!(
        hidden["classification"],
        serde_json::json!({
            "authoring": false,
            "runtimeOnly": false,
            "hidden": true,
            "serializable": true,
            "scriptVisible": true,
        })
    );
    assert_eq!(hidden["displayName"], "Mover");

    for menu in ["", "Gameplay/", "/Walker", "Gameplay//Walker", " Gameplay/Walker"] {
        let error = behavior_descriptor(ScriptJson {
            menu: Some(menu.into()),
            ..mover()
        })
        .unwrap_err();
        assert!(
            matches!(&error, NativeManifestError::InvalidMenuPath { menu: got, .. } if got == menu),
            "{menu:?}: {error}"
        );
    }
    let error = behavior_descriptor(ScriptJson {
        menu: Some("Gameplay/Walker".into()),
        hide_in_menu: true,
        ..mover()
    })
    .unwrap_err();
    assert!(
        matches!(&error, NativeManifestError::HiddenScriptWithMenu { .. }),
        "{error}"
    );
}

/// The Rust twin of the C# script in the engine's
/// `GroupAndFilePath_ReachTheDescriptor` generator test. Both must give the
/// descriptor fields the shared fixture spells.
#[acacia_script_rs::script::script(icon = "editor:camera")]
#[derive(Default, Clone)]
struct Fighter {
    #[field(
        name = "Health",
        order = -2,
        tooltip = "Hit points at spawn.",
        range(0.1, 12.0),
        group = "Stats"
    )]
    max_health: f32,
    #[field(file_path = "*.png", end_group)]
    portrait: String,
    #[field(folder_path)]
    save_folder: String,
    #[field(bitmask("Ground", "Water"))]
    layers: u32,
    #[field(hide)]
    secret: i32,
}

#[test]
fn rust_field_attributes_match_csharp_descriptor() {
    let document = acacia_script_host::manifest_json::render_manifest_from_registry().unwrap();
    let fighter = document
        .scripts
        .into_iter()
        .find(|script| script.name.ends_with("::Fighter"))
        .expect("the Fighter script is linked into this test");
    let descriptor = behavior_descriptor(fighter).unwrap();
    assert_eq!(descriptor["icon"], acacia_api_desc::EditorIcons::CAMERA);
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../dotnet/Acacia/Engine/Tests/Fixtures/field_attribute_parity.json"
    ))
    .unwrap();

    let attributes = |value: &serde_json::Value| -> Vec<acacia_api_desc::FieldAttribute> {
        if value.is_null() {
            return Vec::new();
        }
        serde_json::from_value(value.clone()).unwrap()
    };
    let expected = fixture["fields"].as_array().unwrap();
    let actual = descriptor["fields"].as_array().unwrap();
    let names = |fields: &[serde_json::Value]| fields.iter().map(|field| field["name"].clone()).collect::<Vec<_>>();
    assert_eq!(names(actual), names(expected));
    for (actual, expected) in actual.iter().zip(expected) {
        let name = &expected["name"];
        assert_eq!(actual["displayName"], expected["displayName"], "{name}");
        assert_eq!(actual["visibility"], expected["visibility"], "{name}");
        assert_eq!(
            attributes(&actual["attributes"]),
            attributes(&expected["attributes"]),
            "{name}"
        );
    }
}

/// A field attribute of this crate's own, the Rust twin of a C#
/// `InspectorAttribute` subclass.
#[acacia_script_rs::script::inspector_attribute]
#[derive(Default)]
struct RangeSlider {
    max: f32,
    step: f32,
    label: &'static str,
    snap: bool,
    notches: i32,
}

#[acacia_script_rs::script::inspector_attribute]
struct Wide;

#[acacia_script_rs::script::script]
#[derive(Default, Clone)]
struct Turret {
    #[field(
        inspector = RangeSlider { max: 90.0, step: -0.5, label: "Arc", snap: true, notches: -3 },
        tooltip = "Aim.",
        inspector = Wide
    )]
    arc: f32,
    #[field(inspector = RangeSlider { max: 5.0, ..Default::default() })]
    reach: f32,
}

/// A Rust inspector attribute reaches the field descriptor as a C# one does:
/// keyed by its type, with the fields its literal gives by name, or `null`
/// when it gives none.
#[test]
fn rust_inspector_attributes_reach_the_field_descriptor() {
    let document = acacia_script_host::manifest_json::render_manifest_from_registry().unwrap();
    let turret = document
        .scripts
        .into_iter()
        .find(|script| script.name.ends_with("::Turret"))
        .expect("the Turret script is linked into this test");
    let descriptor = behavior_descriptor(turret).unwrap();
    let slider = "script://Rust/acacia_editor_manifest::RangeSlider";
    assert_eq!(
        descriptor["fields"][0]["attributes"],
        serde_json::json!([
            {
                "name": slider,
                "arguments": {
                    "max": 90.0,
                    "step": -0.5,
                    "label": "Arc",
                    "snap": true,
                    "notches": -3,
                },
            },
            { "name": "Tooltip", "arguments": { "text": "Aim." } },
            { "name": "script://Rust/acacia_editor_manifest::Wide" },
        ])
    );
    assert_eq!(
        descriptor["fields"][1]["attributes"],
        serde_json::json!([{ "name": slider, "arguments": { "max": 5.0 } }]),
        "a field the literal leaves to its default is not an argument"
    );
}

#[test]
fn a_derived_data_name_is_its_own_header() {
    assert_eq!(data_header("Project.Art.Palette"), "Palette");
    assert_eq!(data_header("project::Palette"), "project::Palette");
}

#[test]
fn rust_struct_and_enum_fields_lower_to_table_and_enum() {
    let member = |name: &str, kind: &str| FieldJson {
        name: name.into(),
        kind: kind.into(),
        container: FieldContainer::Single,
        asset_type: None,
        default: None,
        attributes: Vec::new(),
        former_names: Vec::new(),
        fields: Vec::new(),
        variants: Vec::new(),
    };
    let mut script = mover();
    script.fields = vec![
        FieldJson {
            fields: vec![
                member("hp", "i32"),
                FieldJson {
                    fields: vec![member("x", "f32")],
                    ..member("inner", "table")
                },
            ],
            ..member("stats", "table")
        },
        FieldJson {
            variants: vec!["Calm".into(), "Angry".into()],
            ..member("mood", "enum")
        },
        FieldJson {
            container: FieldContainer::List,
            variants: vec!["Calm".into()],
            ..member("moods", "enum")
        },
    ];
    let descriptor = behavior_descriptor(script).unwrap();
    let fields = &descriptor["fields"];
    assert_eq!(fields[0]["ty"]["kind"], "table");
    assert_eq!(fields[0]["ty"]["fields"][0]["name"], "hp");
    assert_eq!(fields[0]["ty"]["fields"][0]["ty"]["kind"], "i32");
    assert_eq!(fields[0]["ty"]["fields"][1]["ty"]["kind"], "table");
    assert_eq!(fields[0]["ty"]["fields"][1]["ty"]["fields"][0]["ty"]["kind"], "f32");
    assert_eq!(
        fields[1]["ty"],
        serde_json::json!({"kind": "enum", "variants": ["Calm", "Angry"]})
    );
    assert_eq!(fields[2]["ty"]["kind"], "array");
    assert_eq!(fields[2]["ty"]["element"]["kind"], "enum");
    let parsed: acacia_api_desc::ComponentDescriptor = serde_json::from_value(descriptor.clone()).unwrap();
    parsed.validate().unwrap();
}

#[test]
fn rust_set_and_dictionary_fields_lower_to_arrays_of_elements_and_rows() {
    let field = |name: &str, kind: &str, container: FieldContainer| FieldJson {
        name: name.into(),
        kind: kind.into(),
        container,
        asset_type: None,
        default: None,
        attributes: Vec::new(),
        former_names: Vec::new(),
        fields: Vec::new(),
        variants: Vec::new(),
    };
    let mut script = mover();
    script.fields = vec![
        field("tags", "string", FieldContainer::Set),
        FieldJson {
            fields: vec![
                field("Key", "string", FieldContainer::Single),
                field("Value", "i32", FieldContainer::Single),
            ],
            ..field("counts", "table", FieldContainer::Dictionary)
        },
    ];
    let descriptor = behavior_descriptor(script).unwrap();
    let fields = &descriptor["fields"];
    assert_eq!(
        fields[0]["ty"],
        serde_json::json!({"kind": "array", "element": {"kind": "string"}})
    );
    assert_eq!(fields[1]["ty"]["kind"], "array");
    let row = &fields[1]["ty"]["element"];
    assert_eq!(row["kind"], "table");
    assert_eq!(row["fields"][0]["name"], "Key");
    assert_eq!(row["fields"][0]["ty"]["kind"], "string");
    assert_eq!(row["fields"][1]["name"], "Value");
    assert_eq!(row["fields"][1]["ty"]["kind"], "i32");
    let parsed: acacia_api_desc::ComponentDescriptor = serde_json::from_value(descriptor.clone()).unwrap();
    parsed.validate().unwrap();
}

#[test]
fn native_script_narrow_integer_fields_keep_their_exact_widths() {
    let mut script = mover();
    script.fields = ["i8", "i16", "u8", "u16"]
        .into_iter()
        .map(|kind| FieldJson {
            name: format!("f_{kind}"),
            kind: kind.into(),
            container: FieldContainer::Single,
            asset_type: None,
            default: Some(serde_json::json!(0)),
            attributes: Vec::new(),
            former_names: Vec::new(),
            fields: Vec::new(),
            variants: Vec::new(),
        })
        .collect();
    let descriptor = behavior_descriptor(script).unwrap();
    let kinds: Vec<&str> = descriptor["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["ty"]["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["i8", "i16", "u8", "u16"]);
    let parsed: acacia_api_desc::ComponentDescriptor = serde_json::from_value(descriptor).unwrap();
    parsed.validate().unwrap();
}
