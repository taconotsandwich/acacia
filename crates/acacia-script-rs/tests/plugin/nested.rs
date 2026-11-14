//! `#[serializable]` structs and unit enums as `#[field]`s: a struct is read from
//! a nested table or from dotted keys and captured as a nested table, an enum is
//! read by member name or integer and captured by name, and both reach the
//! manifest, the reference-field projection and the canonical field metadata.

use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use acacia_script_manifest::FieldContainer;
use acacia_script_rs::__private::{
    AuthoredFieldError, AuthoredScriptFields, CaptureScriptFields, DeserializeFields,
};
use acacia_script_rs::{NodeRef, script, serializable};
use acacia_scripting_core::{ScriptReferenceFieldShape, ScriptReferenceValueShape};

use super::{derived, id_of, load};

#[serializable]
#[derive(Clone, Debug, Default, PartialEq)]
struct Inner {
    x: f32,
}

#[serializable]
#[derive(Clone, Debug, Default, PartialEq)]
struct Stats {
    hp: i32,
    #[formerly_named("label")]
    name: String,
    inner: Inner,
}

#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mood {
    #[default]
    Calm,
    #[formerly_named("Furious")]
    Angry,
}

#[script]
#[derive(Default, Clone, Debug)]
struct Squad {
    #[field]
    #[replicated]
    stats: Stats,
    #[field]
    mood: Mood,
    #[field]
    members: Vec<Stats>,
    #[field]
    moods: Vec<Mood>,
    #[field]
    targets: Vec<NodeRef>,
}

fn authored(entries: &[(&str, Value)]) -> AuthoredScriptFields {
    let table: Table = entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect();
    AuthoredScriptFields::parse(&encode_table(&table).unwrap()).unwrap()
}

fn table(entries: &[(&str, Value)]) -> Value {
    Value::Table(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect(),
    )
}

fn read(entries: &[(&str, Value)]) -> Result<Squad, AuthoredFieldError> {
    let mut squad = Squad::default();
    squad.acacia_deserialize_fields(&authored(entries))?;
    Ok(squad)
}

#[test]
fn a_struct_field_reads_a_nested_table_and_dotted_keys_alike() {
    let squad = read(&[
        (
            "stats",
            table(&[
                ("hp", Value::Integer(3)),
                ("inner", table(&[("x", Value::Float(1.5))])),
            ]),
        ),
        ("stats.name", Value::String("scout".into())),
    ])
    .unwrap();
    assert_eq!(
        squad.stats,
        Stats {
            hp: 3,
            name: "scout".into(),
            inner: Inner { x: 1.5 },
        }
    );
}

#[test]
fn an_unauthored_member_keeps_the_value_already_there() {
    let mut squad = Squad {
        stats: Stats {
            hp: 8,
            name: "kept".into(),
            inner: Inner { x: 2.0 },
        },
        ..Squad::default()
    };
    squad
        .acacia_deserialize_fields(&authored(&[("stats.inner.x", Value::Float(4.0))]))
        .unwrap();
    assert_eq!(squad.stats.hp, 8);
    assert_eq!(squad.stats.name, "kept");
    assert_eq!(squad.stats.inner.x, 4.0);
}

#[test]
fn a_renamed_member_reads_its_former_key_and_its_own_key_wins() {
    let squad = read(&[("stats", table(&[("label", Value::String("old".into()))]))]).unwrap();
    assert_eq!(squad.stats.name, "old");
    let squad = read(&[(
        "stats",
        table(&[
            ("label", Value::String("old".into())),
            ("name", Value::String("new".into())),
        ]),
    )])
    .unwrap();
    assert_eq!(squad.stats.name, "new");
}

#[test]
fn a_bad_member_reports_its_dotted_path() {
    let error = read(&[("stats", table(&[("hp", Value::String("x".into()))]))]).unwrap_err();
    assert!(
        matches!(&error, AuthoredFieldError::TypeMismatch { field, .. } if field == "stats.hp"),
        "{error:?}"
    );
    let error = read(&[(
        "members",
        Value::Array(vec![
            table(&[]),
            table(&[("inner", table(&[("x", Value::Boolean(true))]))]),
        ]),
    )])
    .unwrap_err();
    assert!(
        matches!(&error, AuthoredFieldError::TypeMismatch { field, .. } if field == "members[1].inner.x"),
        "{error:?}"
    );
}

#[test]
fn an_enum_field_reads_a_name_a_former_name_snake_case_or_an_integer() {
    for authored in [
        Value::String("Angry".into()),
        Value::String("Furious".into()),
        Value::String("angry".into()),
        Value::Integer(1),
    ] {
        assert_eq!(read(&[("mood", authored)]).unwrap().mood, Mood::Angry);
    }
    let error = read(&[("mood", Value::String("Sad".into()))]).unwrap_err();
    assert!(
        matches!(&error, AuthoredFieldError::TypeMismatch { field, .. } if field == "mood"),
        "{error:?}"
    );
}

#[test]
fn lists_of_structs_and_enums_read_each_element_from_its_default() {
    let squad = read(&[
        (
            "members",
            Value::Array(vec![
                table(&[("hp", Value::Integer(1))]),
                table(&[
                    ("name", Value::String("b".into())),
                    ("inner.x", Value::Float(0.5)),
                ]),
            ]),
        ),
        (
            "moods",
            Value::Array(vec![Value::String("Angry".into()), Value::Integer(0)]),
        ),
    ])
    .unwrap();
    assert_eq!(
        squad.members,
        vec![
            Stats {
                hp: 1,
                ..Stats::default()
            },
            Stats {
                name: "b".into(),
                inner: Inner { x: 0.5 },
                ..Stats::default()
            },
        ]
    );
    assert_eq!(squad.moods, vec![Mood::Angry, Mood::Calm]);
}

#[test]
fn capture_writes_structs_as_nested_tables_and_enums_by_name() {
    let squad = Squad {
        stats: Stats {
            hp: 2,
            name: "a".into(),
            inner: Inner { x: 0.25 },
        },
        mood: Mood::Angry,
        moods: vec![Mood::Calm],
        ..Squad::default()
    };
    let captured = squad.acacia_capture_fields();
    let stats = table(&[
        ("hp", Value::Integer(2)),
        ("inner", table(&[("x", Value::Float(0.25))])),
        ("name", Value::String("a".into())),
    ]);
    assert_eq!(captured[0], ("stats".into(), stats));
    assert_eq!(captured[1], ("mood".into(), Value::String("Angry".into())));
    assert_eq!(
        captured[3],
        (
            "moods".into(),
            Value::Array(vec![Value::String("Calm".into())])
        )
    );

    let mut copy = Squad::default();
    let entries: Vec<(&str, Value)> = captured
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    copy.acacia_deserialize_fields(&authored(&entries)).unwrap();
    assert_eq!(copy.stats, squad.stats);
    assert_eq!(copy.mood, squad.mood);
    assert_eq!(copy.moods, squad.moods);
}

#[test]
fn the_manifest_lists_struct_members_and_enum_variants() {
    let manifest = acacia_script_rs::render_manifest_from_registry().unwrap();
    let script = manifest
        .scripts
        .iter()
        .find(|script| script.name == derived("Squad"))
        .unwrap();
    let field = |name: &str| {
        script
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap()
    };

    let stats = field("stats");
    assert_eq!(
        (stats.kind.as_str(), stats.container),
        ("table", FieldContainer::Single)
    );
    let members: Vec<(&str, &str)> = stats
        .fields
        .iter()
        .map(|member| (member.name.as_str(), member.kind.as_str()))
        .collect();
    assert_eq!(
        members,
        [("hp", "i32"), ("name", "string"), ("inner", "table")]
    );
    assert_eq!(stats.fields[1].former_names, ["label"]);
    assert_eq!(stats.fields[2].fields[0].name, "x");

    let mood = field("mood");
    assert_eq!(mood.kind, "enum");
    assert_eq!(mood.variants, ["Calm", "Angry"]);
    assert_eq!(mood.default, Some(serde_json::json!("Calm")));
    assert_eq!(
        (field("members").kind.as_str(), field("members").container),
        ("table", FieldContainer::List)
    );
    assert_eq!(
        (field("moods").kind.as_str(), field("moods").container),
        ("enum", FieldContainer::List)
    );
}

#[test]
fn a_list_of_node_references_remaps_each_element() {
    let sequence = ScriptReferenceFieldShape::Sequence(ScriptReferenceValueShape::Direct);
    let registered = load().script_reference_fields().unwrap();
    let fields = registered.fields(&derived("Squad")).unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(
        (fields[0].name.as_str(), &fields[0].shape),
        ("targets", &sequence)
    );

    let manifest = acacia_script_rs::render_manifest_from_registry().unwrap();
    let documented = acacia_script_rs::document_script_reference_fields(&manifest).unwrap();
    assert_eq!(documented.fields(&derived("Squad")), Some(fields));
}

#[test]
fn the_registered_entry_keeps_the_member_tree() {
    let registry = load();
    let entry = registry.get(id_of(&derived("Squad"))).unwrap();
    let stats = &entry.fields()[0];
    assert!(stats.replication.replicated);
    let names: Vec<&str> = stats
        .children
        .iter()
        .map(|child| child.name.as_str())
        .collect();
    assert_eq!(names, ["hp", "name", "inner"]);
    assert!(
        stats
            .children
            .iter()
            .all(|child| !child.replication.replicated)
    );
    assert_eq!(entry.fields()[1].variants, ["Calm", "Angry"]);
}

#[cfg(feature = "replication")]
#[test]
fn struct_fields_flatten_to_dotted_leaves_and_round_trip_through_the_codec() {
    use acacia_ecs::World;
    use acacia_script_rs::register_script_components;
    use acacia_script_rs::replication::{
        capture_script_fields, prepare_script_fields, script_field_metadata,
    };
    use acacia_scripting_core::field_map::{DYNAMIC_TAG_AGGREGATE, DynamicFieldKind};

    let mut registry = load();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    let entry = registry.get(id_of(&derived("Squad"))).unwrap();
    let metadata = script_field_metadata(entry).unwrap();

    let fixed: Vec<(&str, u8, bool)> = metadata
        .fields
        .iter()
        .map(|field| {
            (
                field.name.as_str(),
                field.type_tag,
                field.replication.replicated,
            )
        })
        .collect();
    assert_eq!(fixed, [("stats.hp", 1, true), ("stats.inner.x", 0, true)]);
    let dynamic = |name: &str| {
        metadata
            .dynamic_fields
            .iter()
            .find(|field| field.name == name)
            .unwrap()
    };
    assert_eq!(dynamic("stats.name").kind, DynamicFieldKind::Scalar);
    assert!(dynamic("stats.name").replication.replicated);
    assert_eq!(dynamic("mood").kind, DynamicFieldKind::Scalar);
    let members = dynamic("members");
    assert_eq!(
        (members.kind, members.element_tag),
        (DynamicFieldKind::List, DYNAMIC_TAG_AGGREGATE)
    );
    let paths: Vec<&str> = members
        .element_layout
        .iter()
        .map(|leaf| leaf.path.as_str())
        .collect();
    assert_eq!(paths, ["hp", "name", "inner.x"]);

    let component = entry.component_type_id().unwrap();
    let entity = world.spawn();
    let squad = Squad {
        stats: Stats {
            hp: 7,
            name: "lead".into(),
            inner: Inner { x: 3.0 },
        },
        mood: Mood::Angry,
        members: vec![Stats {
            hp: 1,
            name: "m".into(),
            inner: Inner { x: 0.5 },
        }],
        moods: vec![Mood::Angry, Mood::Calm],
        targets: Vec::new(),
    };
    world
        .add_boxed_component_by_id(entity, component, Box::new(squad.clone()))
        .unwrap();
    let snapshot = capture_script_fields(&world, entity, entry, &metadata).unwrap();
    let staged = prepare_script_fields(&world, None, entry, &metadata, &snapshot).unwrap();
    let staged = staged.downcast_ref::<Squad>().unwrap();
    assert_eq!(staged.stats, squad.stats);
    assert_eq!(staged.mood, squad.mood);
    assert_eq!(staged.members, squad.members);
    assert_eq!(staged.moods, squad.moods);
}
