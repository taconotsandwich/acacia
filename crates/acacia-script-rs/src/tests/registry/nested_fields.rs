// ---- Struct and enum fields ------------------------------------------------

const fn leaf(name: &'static str, kind: FieldKind) -> FieldMeta {
    FieldMeta {
        replication: acacia_scripting_core::ReplicationPolicy::NONE,
        name,
        asset_type: None,
        kind,
        list: false,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    }
}

const fn table(name: &'static str, list: bool, children: &'static [FieldMeta]) -> FieldMeta {
    FieldMeta {
        kind: FieldKind::Table,
        list,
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
static STATS: [FieldMeta; 2] = [leaf("hp", FieldKind::I32), table("inner", false, &INNER)];
static SQUAD: [FieldMeta; 3] = [
    table("stats", false, &STATS),
    enumeration("mood", &["Calm", "Angry"]),
    table("members", true, &STATS),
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
    assert!(members.list);
    assert_eq!(names(members), ["hp", "inner"]);
}

#[test]
fn malformed_struct_and_enum_shapes_are_rejected() {
    static LISTED: [FieldMeta; 1] = [FieldMeta {
        list: true,
        ..leaf("hp", FieldKind::I32)
    }];
    static HOLLOW: [FieldMeta; 1] = [table("empty", false, &[])];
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
            table("members", true, &LISTED),
            "struct elements that hold a list or no member",
        ),
        (
            table("members", true, &HOLLOW),
            "struct elements that hold a list or no member",
        ),
        (leaf("stats.hp", FieldKind::I32), "has a '.' in its name"),
        (
            table("stats", false, leak(vec![leaf("a.b", FieldKind::I32)])),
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
