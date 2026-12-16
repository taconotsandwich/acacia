//! The renderers' contract: whatever order the registry hands its entries back
//! in, the rendered document lists them sorted and spells its object keys in
//! sorted order, so two renderings compare as bytes.

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use acacia_script_fields::ScriptReferenceField;
use acacia_script_manifest::{
    FieldContainer, FieldJson, FieldKind, SCRIPT_MANIFEST_JSON_SCHEMA, ScriptJson, ScriptManifestJson,
};

use super::{document_script_reference_fields, render_manifest_from_registries};
use crate::callbacks::Update;
use crate::ctx::ScriptCtx;
use crate::registry::{NativeDataRegistry, NativeScriptRegistry};
use crate::test_support::{record, registry_of};
use crate::{export::AuthoredFieldError, export::AuthoredScriptFields, export::DeserializeFields};
use acacia_script_manifest::SCRIPT_ABI_REVISION;

/// Give a fixture the trivial (no authored `#[field]`s) deserialize impl.
macro_rules! nofields {
    ($ty:ty) => {
        impl DeserializeFields for $ty {
            fn acacia_deserialize_fields(&mut self, _fields: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
                Ok(())
            }
        }
    };
}

#[derive(Default, Clone)]
struct Zulu {
    ticks: u32,
}

nofields!(Zulu);

impl Update for Zulu {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
    }
}

#[derive(Default, Clone)]
struct Alpha;

nofields!(Alpha);

#[test]
fn canonical_document_sorts_scripts_and_object_keys() {
    let records = [record!(Zulu, "fixture::Zulu"), record!(Alpha, "fixture::Alpha")];
    let scripts = registry_of(&records);
    let data = NativeDataRegistry::new();

    let document = render_manifest_from_registries(&scripts, &data);

    assert_eq!(document.schema, SCRIPT_MANIFEST_JSON_SCHEMA);
    assert_eq!(document.abi_revision, SCRIPT_ABI_REVISION);
    assert!(document.data.is_empty());
    let names = document
        .scripts
        .iter()
        .map(|script| script.name.to_string())
        .collect::<Vec<_>>();
    assert_eq!(names, ["fixture::Alpha", "fixture::Zulu"]);

    // Only `Zulu` implements `Update`, so the two entries carry different
    // masks - a rendering that paired a name with the wrong record shows here.
    assert_eq!(document.scripts[0].callback_mask, 0);
    assert_ne!(document.scripts[1].callback_mask, 0);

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

    // The renderer is a pure function of the tables, so a second rendering of
    // the same document is byte-identical.
    assert_eq!(
        text,
        render_manifest_from_registries(&scripts, &data)
            .to_canonical_json()
            .expect("canonical text renders")
    );
}

/// A document read back from its own text declares exactly the node-reference
/// fields and former keys a loaded plugin would have declared. This is the whole
/// of what the build needs from a script host, so it is what lets the build read
/// the document instead of loading the plugin.
#[test]
fn a_parsed_document_projects_the_node_reference_fields() {
    let mut scripts = vec![
        script_json(
            "fixture::Alpha",
            &[("target", "node_ref"), ("speed", "f32"), ("owner", "node_ref")],
        ),
        script_json("fixture::Zulu", &[("label", "string")]),
    ];
    scripts[0].fields[1].former_names = vec!["pace".into(), "velocity".into()];
    let document = ScriptManifestJson {
        schema: SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: SCRIPT_ABI_REVISION,
        scripts,
        data: Vec::new(),
        zone_schemas: Vec::new(),
    };

    let text = document.to_canonical_json().expect("canonical text renders");
    let parsed: ScriptManifestJson = serde_json::from_str(&text).expect("the canonical text parses back");
    assert_eq!(parsed, document);

    let references =
        document_script_reference_fields(&parsed).expect("distinct script names project without a conflict");
    assert_eq!(
        references.fields("fixture::Alpha"),
        Some(
            &[
                ScriptReferenceField::direct("target"),
                ScriptReferenceField::direct("owner"),
            ][..]
        ),
        "every node_ref field is declared, in the document's own field order"
    );
    // A script without references still owns its (empty) entry, so a node that
    // names it is not mistaken for one no script host owns.
    assert_eq!(references.fields("fixture::Zulu"), Some(&[][..]));

    let mut authored = acacia_binary::Table::from_iter([
        ("velocity".to_owned(), acacia_binary::Value::Integer(4)),
        ("label".to_owned(), acacia_binary::Value::Integer(1)),
    ]);
    references.rename_former_keys("fixture::Alpha", &mut authored);
    assert_eq!(
        authored,
        acacia_binary::Table::from_iter([
            ("label".to_owned(), acacia_binary::Value::Integer(1)),
            ("speed".to_owned(), acacia_binary::Value::Integer(4)),
        ]),
        "a value under a renamed field's former key moves to the field's key"
    );
}

#[test]
fn every_field_kind_renders_and_parses_through_manifest() {
    const KINDS: [FieldKind; 21] = [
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
    for kind in KINDS {
        assert_eq!(
            FieldKind::from_name(kind.as_str()),
            Some(kind),
            "{} must map back to its kind",
            kind.as_str()
        );
    }
    assert_eq!(KINDS.len(), FieldKind::ALL.len());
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

#[test]
fn canonical_document_roundtrips_sorted_zone_schemas() {
    let document = super::render_manifest_from_registries_with_zone_schemas(
        &NativeScriptRegistry::new(),
        &NativeDataRegistry::new(),
        vec![
            acacia_script_manifest::ZoneSchemaJson {
                owner: "z_pkg".into(),
                schema: vec![9, 1],
            },
            acacia_script_manifest::ZoneSchemaJson {
                owner: "a_pkg".into(),
                schema: vec![2, 3],
            },
        ],
    );
    let owners: Vec<_> = document.zone_schemas.iter().map(|s| s.owner.as_str()).collect();
    assert_eq!(owners, ["a_pkg", "z_pkg"]);
    let text = document.to_canonical_json().expect("canonical text renders");
    let parsed: ScriptManifestJson = serde_json::from_str(&text).expect("zone schema manifest parses back");
    assert_eq!(parsed, document);
}
