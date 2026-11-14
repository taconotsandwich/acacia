// ---- Struct and enum fields ------------------------------------------------

const fn leaf(name: &'static str, kind: FieldKind) -> FieldMeta {
    FieldMeta {
        replication: acacia_scripting_core::ReplicationPolicy::NONE,
        name,
        asset_type: None,
        kind,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    }
}

const fn table(
    name: &'static str,
    container: FieldContainer,
    children: &'static [FieldMeta],
) -> FieldMeta {
    FieldMeta {
        kind: FieldKind::Table,
        container,
        children,
        ..leaf(name, FieldKind::Table)
    }
}

const fn enumeration(name: &'static str, variants: &'static [&'static str]) -> FieldMeta {
    FieldMeta {
        variants,
        ..leaf(name, FieldKind::Enum)
    }
}

static INNER: [FieldMeta; 1] = [leaf("x", FieldKind::F32)];
static STATS: [FieldMeta; 2] = [leaf("hp", FieldKind::I32), table("inner", FieldContainer::Single, &INNER)];
static SQUAD: [FieldMeta; 3] = [
    table("stats", FieldContainer::Single, &STATS),
    enumeration("mood", &["Calm", "Angry"]),
    table("members", FieldContainer::List, &STATS),
];

fn squad_record(fields: &'static [FieldMeta], blob: &'static [u8]) -> ScriptRecord {
    ScriptRecord {
        fields,
        field_defaults: blob,
        ..bare_record("test_game::Squad")
    }
}

fn leak(fields: alloc::vec::Vec<FieldMeta>) -> &'static [FieldMeta] {
    alloc::vec::Vec::leak(fields)
}

#[test]
fn struct_members_and_enum_variants_reach_the_host() {
    let blob = defaults_blob(&[
        (
            String::from("stats"),
            Value::Table(
                [
                    (String::from("hp"), Value::Integer(3)),
                    (
                        String::from("inner"),
                        Value::Table([(String::from("x"), Value::Float(0.5))].into()),
                    ),
                ]
                .into(),
            ),
        ),
        (String::from("mood"), Value::String(String::from("Angry"))),
    ]);
    let registry = register_one(&squad_record(&SQUAD, blob)).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Squad"))
        .unwrap();
    let [stats, mood, members] = entry.fields() else {
        panic!("expected three fields, got {:?}", entry.fields());
    };
    fn names(field: &crate::registry::ScriptFieldInfo) -> alloc::vec::Vec<&str> {
        field.children.iter().map(|child| child.name.as_str()).collect()
    }
    assert_eq!(names(stats), ["hp", "inner"]);
    assert_eq!(names(&stats.children[1]), ["x"]);
    assert!(stats.default.is_some());
    assert_eq!(mood.variants, ["Calm", "Angry"]);
    assert_eq!(mood.default, Some(Value::String(String::from("Angry"))));
    assert_eq!(members.container, FieldContainer::List);
    assert_eq!(names(members), ["hp", "inner"]);
}

#[test]
fn malformed_struct_and_enum_shapes_are_rejected() {
    static LISTED: [FieldMeta; 1] = [FieldMeta {
        container: FieldContainer::List,
        ..leaf("hp", FieldKind::I32)
    }];
    static HOLLOW: [FieldMeta; 1] = [table("empty", FieldContainer::Single, &[])];
    let cases: [(FieldMeta, &str); 9] = [
        (
            FieldMeta {
                children: &INNER,
                ..leaf("speed", FieldKind::F32)
            },
            "struct members on a field that is not a struct",
        ),
        (
            FieldMeta {
                variants: &["Calm"],
                ..leaf("speed", FieldKind::F32)
            },
            "enum variants on a field that is not an enum",
        ),
        (enumeration("mood", &[]), "an enum with no variants"),
        (enumeration("mood", &["Calm", ""]), "an empty variant name"),
        (
            enumeration("mood", &["Calm", "Calm"]),
            "a variant name more than once",
        ),
        (
            table("members", FieldContainer::List, &LISTED),
            "struct elements that hold a list or no member",
        ),
        (
            table("members", FieldContainer::List, &HOLLOW),
            "struct elements that hold a list or no member",
        ),
        (leaf("stats.hp", FieldKind::I32), "has a '.' in its name"),
        (
            table("stats", FieldContainer::Single, leak(vec![leaf("a.b", FieldKind::I32)])),
            "`test_game::Squad.stats` field `a.b` has a '.' in its name",
        ),
    ];
    for (meta, needle) in cases {
        let err = register_err(&squad_record(leak(vec![meta]), &[]));
        assert!(
            malformed_reason(&err, needle),
            "expected {needle:?} for {meta:?}, got {err:?}"
        );
    }
}

#[test]
fn struct_and_enum_defaults_are_checked_member_by_member() {
    let bad_member = defaults_blob(&[(
        String::from("stats"),
        Value::Table([(String::from("hp"), Value::String(String::from("lots")))].into()),
    )]);
    let err = register_err(&squad_record(&SQUAD, bad_member));
    assert!(
        malformed_reason(&err, "default for field `stats`") && malformed_reason(&err, "stats.hp"),
        "expected a member path in the error, got {err:?}"
    );

    let bad_variant = defaults_blob(&[(String::from("mood"), Value::String(String::from("Sad")))]);
    let err = register_err(&squad_record(&SQUAD, bad_variant));
    assert!(
        malformed_reason(&err, "default for field `mood`") && malformed_reason(&err, "Sad"),
        "expected an unknown-variant error, got {err:?}"
    );

    let bad_element = defaults_blob(&[(
        String::from("members"),
        Value::Array(vec![Value::Table(
            [(
                String::from("inner"),
                Value::Table([(String::from("x"), Value::Boolean(true))].into()),
            )]
            .into(),
        )]),
    )]);
    let err = register_err(&squad_record(&SQUAD, bad_element));
    assert!(
        malformed_reason(&err, "members[0].inner.x"),
        "expected an element path in the error, got {err:?}"
    );
}

// ---- Set and dictionary fields ---------------------------------------------

const fn dictionary(name: &'static str, roles: &'static [FieldMeta]) -> FieldMeta {
    FieldMeta {
        container: FieldContainer::Dictionary,
        children: roles,
        ..leaf(name, FieldKind::Table)
    }
}

static COUNTS: [FieldMeta; 2] = [leaf("Key", FieldKind::String), leaf("Value", FieldKind::I32)];

#[test]
fn set_and_dictionary_fields_reach_the_host_with_their_defaults_checked() {
    static FIELDS: [FieldMeta; 2] = [
        dictionary("counts", &COUNTS),
        FieldMeta {
            container: FieldContainer::Set,
            ..leaf("tags", FieldKind::String)
        },
    ];
    let row = |key: Value, value: Option<Value>| {
        let mut row = acacia_binary::Table::new();
        row.insert(String::from("Key"), key);
        if let Some(value) = value {
            row.insert(String::from("Value"), value);
        }
        Value::Table(row)
    };
    let blob = defaults_blob(&[
        (
            String::from("counts"),
            Value::Array(vec![row(Value::String(String::from("a")), Some(Value::Integer(1)))]),
        ),
        (
            String::from("tags"),
            Value::Array(vec![Value::String(String::from("t"))]),
        ),
    ]);
    let registry = register_one(&squad_record(&FIELDS, blob)).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Squad"))
        .unwrap();
    let [counts, tags] = entry.fields() else {
        panic!("expected two fields, got {:?}", entry.fields());
    };
    assert_eq!(counts.container, FieldContainer::Dictionary);
    assert_eq!(counts.children[1].kind, FieldKind::I32);
    assert_eq!(tags.container, FieldContainer::Set);

    for (rows, needle) in [
        (
            vec![row(Value::String(String::from("a")), None)],
            "counts[0]",
        ),
        (
            vec![row(
                Value::String(String::from("a")),
                Some(Value::String(String::from("many"))),
            )],
            "counts[0].Value",
        ),
    ] {
        let blob = defaults_blob(&[(String::from("counts"), Value::Array(rows))]);
        let err = register_err(&squad_record(&FIELDS, blob));
        assert!(
            malformed_reason(&err, "default for field `counts`") && malformed_reason(&err, needle),
            "expected {needle:?} in the error, got {err:?}"
        );
    }
}

#[test]
fn malformed_dictionary_shapes_are_rejected() {
    static SWAPPED: [FieldMeta; 2] = [leaf("Value", FieldKind::I32), leaf("Key", FieldKind::String)];
    static KEY_ONLY: [FieldMeta; 1] = [leaf("Key", FieldKind::String)];
    static LISTED_KEY: [FieldMeta; 2] = [
        FieldMeta {
            container: FieldContainer::List,
            ..leaf("Key", FieldKind::String)
        },
        leaf("Value", FieldKind::I32),
    ];
    static NODE_KEY: [FieldMeta; 2] = [leaf("Key", FieldKind::NodeRef), leaf("Value", FieldKind::I32)];
    static ASSET_KEY: [FieldMeta; 2] = [leaf("Key", FieldKind::AssetRef), leaf("Value", FieldKind::I32)];
    static HOLLOW_VALUE: [FieldMeta; 2] = [
        leaf("Key", FieldKind::String),
        table("Value", FieldContainer::Single, &[]),
    ];
    static HOLDS_MAP: [FieldMeta; 1] = [dictionary("counts", &COUNTS)];
    let rows = "a dictionary whose rows are not one `Key` and one `Value`";
    let reference = "a dictionary key that is a reference";
    let flatten = "struct elements that hold a list or no member";
    let cases: [(FieldMeta, &str); 7] = [
        (dictionary("counts", &SWAPPED), rows),
        (dictionary("counts", &KEY_ONLY), rows),
        (dictionary("counts", &LISTED_KEY), rows),
        (dictionary("counts", &NODE_KEY), reference),
        (dictionary("counts", &ASSET_KEY), reference),
        (dictionary("counts", &HOLLOW_VALUE), flatten),
        (table("members", FieldContainer::Set, &HOLDS_MAP), flatten),
    ];
    for (meta, needle) in cases {
        let err = register_err(&squad_record(leak(vec![meta]), &[]));
        assert!(
            malformed_reason(&err, needle),
            "expected {needle:?} for {meta:?}, got {err:?}"
        );
    }
}
