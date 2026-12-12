//! The document's own contract: canonical text has sorted object keys and parses
//! back to the document it was rendered from, and the field-kind vocabulary is
//! two-way.

use super::{
    DataJson, FieldContainer, FieldJson, FieldKind, SCRIPT_ABI_REVISION, SCRIPT_MANIFEST_JSON_SCHEMA, ScriptJson,
    ScriptManifestJson, ZoneSchemaJson,
};

/// The canonical text is what two builds compare, so its object keys are sorted
/// and rendering it twice gives the same bytes.
#[test]
fn canonical_text_sorts_object_keys() {
    let document = ScriptManifestJson {
        schema: SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: SCRIPT_ABI_REVISION,
        scripts: vec![script_json(
            "fixture::Alpha",
            &[("target", "node_ref"), ("speed", "f32")],
        )],
        data: vec![DataJson {
            name: "fixture::Palette".to_string(),
            type_id: 3,
            size: 4,
            align: 4,
            fields: Vec::new(),
        }],
        zone_schemas: vec![ZoneSchemaJson {
            owner: "fixture".to_string(),
            schema: vec![1, 2, 3],
        }],
    };

    let text = document.to_canonical_json().expect("canonical text renders");
    let keys = ["abi_revision", "data", "schema", "scripts", "zone_schemas"];
    let positions = keys.map(|key| {
        text.find(&format!("\"{key}\""))
            .unwrap_or_else(|| panic!("{key} missing from {text}"))
    });
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "top-level keys are not sorted: {text}"
    );
    assert_eq!(
        text,
        document.to_canonical_json().expect("canonical text renders"),
        "rendering is a pure function of the document"
    );
}

/// A reader gets back exactly what was written: the text is the whole contract
/// between the image that rendered it and the tool that reads it.
#[test]
fn canonical_text_parses_back_to_the_same_document() {
    let document = ScriptManifestJson {
        schema: SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: SCRIPT_ABI_REVISION,
        scripts: vec![
            script_json("fixture::Alpha", &[("target", "node_ref")]),
            script_json("fixture::Zulu", &[("label", "string")]),
        ],
        data: Vec::new(),
        zone_schemas: Vec::new(),
    };

    let text = document.to_canonical_json().expect("canonical text renders");
    let parsed: ScriptManifestJson = serde_json::from_str(&text).expect("the canonical text parses back");
    assert_eq!(parsed, document);
}

#[test]
fn a_manifest_rejects_unsupported_schema_and_abi_versions() {
    let current = ScriptManifestJson {
        schema: SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: SCRIPT_ABI_REVISION,
        scripts: Vec::new(),
        data: Vec::new(),
        zone_schemas: Vec::new(),
    };
    let canonical = current.to_canonical_json().unwrap();
    assert_eq!(serde_json::from_str::<ScriptManifestJson>(&canonical).unwrap(), current);
    for (document, field, version) in [
        (
            ScriptManifestJson {
                schema: current.schema + 1,
                ..current.clone()
            },
            "schema",
            current.schema,
        ),
        (
            ScriptManifestJson {
                abi_revision: current.abi_revision + 1,
                ..current.clone()
            },
            "ABI revision",
            current.abi_revision,
        ),
    ] {
        let json = document.to_canonical_json().unwrap();
        let error = serde_json::from_str::<ScriptManifestJson>(&json).unwrap_err();
        assert!(error.to_string().starts_with(&format!(
            "unsupported script manifest {field} {}; expected {version}; rebuild native scripts",
            version + 1
        )));
    }
}

/// The field kind names are a two-way vocabulary: a renderer writes them and a
/// consumer that reads the JSON instead of the records maps them back. Every
/// kind must survive the round trip, or a field of the missing kind is
/// unreadable to every JSON consumer.
#[test]
fn every_field_kind_name_maps_back_to_its_kind() {
    for kind in FieldKind::ALL {
        assert_eq!(
            FieldKind::from_name(kind.as_str()),
            Some(kind),
            "{} must map back to its kind",
            kind.as_str()
        );
    }
    assert_eq!(FieldKind::from_name("entity_ref"), None);
}

/// A field's container is written only when it is not a single value, by its
/// snake-case name, and reads back to the same container.
#[test]
fn a_field_container_renders_only_when_it_is_a_collection() {
    let mut script = script_json("fixture::Alpha", &[("counts", "table"), ("speed", "f32")]);
    script.fields[0].container = FieldContainer::Dictionary;
    let text = serde_json::to_string(&script.fields).expect("fields render");
    assert!(text.contains(r#""container":"dictionary""#), "{text}");
    assert_eq!(text.matches("container").count(), 1, "{text}");

    for container in [FieldContainer::List, FieldContainer::Set, FieldContainer::Dictionary] {
        script.fields[0].container = container;
        let text = serde_json::to_string(&script).expect("script renders");
        let parsed: ScriptJson = serde_json::from_str(&text).expect("script parses back");
        assert_eq!(parsed.fields[0].container, container);
        assert_eq!(parsed.fields[1].container, FieldContainer::Single);
    }
}

#[test]
fn field_kind_discriminants_are_pinned_and_dense() {
    let kinds = [
        FieldKind::Bool,
        FieldKind::I8,
        FieldKind::I16,
        FieldKind::I32,
        FieldKind::I64,
        FieldKind::U8,
        FieldKind::U16,
        FieldKind::U32,
        FieldKind::U64,
        FieldKind::F32,
        FieldKind::F64,
        FieldKind::Char,
        FieldKind::String,
        FieldKind::Vec2,
        FieldKind::Vec3,
        FieldKind::Vec4,
        FieldKind::Quat,
        FieldKind::NodeRef,
        FieldKind::AssetRef,
        FieldKind::Table,
        FieldKind::Enum,
    ];
    for (expected, kind) in kinds.into_iter().enumerate() {
        assert_eq!(kind as u32, expected as u32);
    }
}

#[test]
fn field_container_discriminants_are_pinned_and_dense() {
    let containers = [
        FieldContainer::Single,
        FieldContainer::List,
        FieldContainer::Set,
        FieldContainer::Dictionary,
    ];
    for (expected, container) in containers.into_iter().enumerate() {
        assert_eq!(container as u32, expected as u32);
    }
}

/// A minimal script entry carrying `fields`, given as `(name, kind)` pairs.
fn script_json(name: &str, fields: &[(&str, &str)]) -> ScriptJson {
    ScriptJson {
        name: name.to_string(),
        type_id: 0,
        callback_mask: 0,
        execution_order: 0,
        size: 0,
        align: 1,
        component_reads: Vec::new(),
        component_writes: Vec::new(),
        resource_reads: Vec::new(),
        resource_writes: Vec::new(),
        event_reads: Vec::new(),
        fields: fields
            .iter()
            .map(|(name, kind)| FieldJson {
                name: name.to_string(),
                kind: kind.to_string(),
                container: FieldContainer::Single,
                asset_type: None,
                default: None,
                attributes: Vec::new(),
                former_names: Vec::new(),
                fields: Vec::new(),
                variants: Vec::new(),
            })
            .collect(),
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
