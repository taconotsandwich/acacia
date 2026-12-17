// ---- Authored-field metadata -----------------------------------------------

#[test]
fn field_metadata_round_trips_through_the_registry() {
    // A record advertising three authored fields exactly as the derive emits
    // them - including a `Vec<Vec3>`, which rides as the element kind plus the
    // list flag. The registry mirrors runtime schema without materializing
    // defaults.
    static FIELDS: [FieldMeta; 3] = [
        FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: "speed",
            asset_type: None,
            kind: FieldKind::F32,
            container: FieldContainer::Single,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
        FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: "target",
            asset_type: None,
            kind: FieldKind::NodeRef,
            container: FieldContainer::Single,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
        FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: "waypoints",
            asset_type: None,
            kind: FieldKind::Vec3,
            container: FieldContainer::List,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
    ];
    let record = ScriptRecord {
        fields: &FIELDS,
        ..bare_record("test_game::Mover")
    };
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(core::slice::from_ref(&record), None).unwrap();

    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    let fields = entry.fields();
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0].name, "speed");
    assert_eq!(fields[0].kind, FieldKind::F32);
    assert_eq!(fields[0].container, FieldContainer::Single);
    assert_eq!(fields[1].name, "target");
    assert_eq!(fields[1].kind, FieldKind::NodeRef);
    assert_eq!(fields[1].container, FieldContainer::Single);
    // The list field keeps its element kind and adds the arity, so a consumer
    // that only understands kinds still reads `Vec3` here.
    assert_eq!(fields[2].name, "waypoints");
    assert_eq!(fields[2].kind, FieldKind::Vec3);
    assert_eq!(fields[2].container, FieldContainer::List);
}

#[test]
fn field_metadata_is_absent_when_a_script_has_no_fields() {
    let records = [mover_record("test_game::Mover")];
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(&records, None).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert!(entry.fields().is_empty());
}

#[test]
fn field_attributes_reach_the_host_and_bad_ones_fail() {
    static ATTRIBUTES: [FieldAttribute; 5] = [
        FieldAttribute::Tooltip("Units per second."),
        FieldAttribute::Range { min: 0.0, max: 8.5 },
        FieldAttribute::Bitmask(&["Ground", "Water"]),
        FieldAttribute::Inspector {
            name: "test_game::RangeSlider",
            arguments: &[InspectorArgument {
                name: "max",
                value: InspectorValue::Float(90.0),
            }],
        },
        FieldAttribute::Inspector {
            name: "test_game::Wide",
            arguments: &[],
        },
    ];
    static FIELDS: [FieldMeta; 1] = [FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "speed",
        asset_type: None,
        kind: FieldKind::F32,
        container: FieldContainer::Single,
        attributes: &ATTRIBUTES,
        former_names: &[],
        children: &[],
        variants: &[],
    }];
    let record = ScriptRecord {
        fields: &FIELDS,
        ..bare_record("test_game::Mover")
    };
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(core::slice::from_ref(&record), None).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert_eq!(entry.fields()[0].attributes, &ATTRIBUTES[..]);

    static INVERTED: [FieldAttribute; 1] = [FieldAttribute::Range { min: 2.0, max: 1.0 }];
    static UNBOUNDED: [FieldAttribute; 1] = [FieldAttribute::Range {
        min: 0.0,
        max: f32::INFINITY,
    }];
    static REPEATED: [FieldAttribute; 2] = [FieldAttribute::Hide, FieldAttribute::Hide];
    const fn inspector(
        name: &'static str,
        arguments: &'static [InspectorArgument],
    ) -> FieldAttribute {
        FieldAttribute::Inspector { name, arguments }
    }
    const fn argument(name: &'static str, value: InspectorValue) -> InspectorArgument {
        InspectorArgument { name, value }
    }
    static UNDERIVED: [FieldAttribute; 1] = [inspector("RangeSlider", &[])];
    static ARGUMENT_TWICE: [FieldAttribute; 1] = [inspector(
        "test_game::RangeSlider",
        &[
            argument("max", InspectorValue::Int(1)),
            argument("max", InspectorValue::Int(2)),
        ],
    )];
    static ENDLESS: [FieldAttribute; 1] = [inspector(
        "test_game::RangeSlider",
        &[argument("max", InspectorValue::Float(f64::NAN))],
    )];
    static INSPECTOR_TWICE: [FieldAttribute; 2] = [
        inspector("test_game::Wide", &[]),
        inspector("test_game::Wide", &[]),
    ];
    for (attributes, message) in [
        (&INVERTED[..], "minimum above its maximum"),
        (&UNBOUNDED[..], "not finite"),
        (&REPEATED[..], "more than one `hide`"),
        (&UNDERIVED[..], "not a `<crate>::<Type>` name"),
        (&ARGUMENT_TWICE[..], "repeated argument `max`"),
        (&ENDLESS[..], "`max` is not finite"),
        (&INSPECTOR_TWICE[..], "more than one `test_game::Wide`"),
    ] {
        let fields: &'static [FieldMeta] = Vec::leak(vec![FieldMeta {
            attributes,
            ..FIELDS[0]
        }]);
        let record = ScriptRecord {
            fields,
            ..bare_record("test_game::Mover")
        };
        let err = NativeScriptRegistry::new()
            .register_records(core::slice::from_ref(&record), None)
            .unwrap_err();
        assert!(
            matches!(&err, RegistryError::MalformedManifest { reason }
                if reason.contains("test_game::Mover") && reason.contains(message)),
            "{message}: got {err:?}"
        );
    }
}

#[test]
fn empty_field_name_is_rejected() {
    static FIELDS: [FieldMeta; 1] = [FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "",
        asset_type: None,
        kind: FieldKind::Bool,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    }];
    let record = ScriptRecord {
        fields: &FIELDS,
        ..bare_record("test_game::Mover")
    };
    let mut registry = NativeScriptRegistry::new();
    let err = registry.register_records(core::slice::from_ref(&record), None).unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("empty authored field name")),
        "expected an empty-field-name error, got {err:?}"
    );
}

#[test]
fn reserved_metadata_field_name_is_rejected() {
    static FIELDS: [FieldMeta; 1] = [FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "__acacia",
        asset_type: None,
        kind: FieldKind::Bool,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    }];
    let record = ScriptRecord {
        fields: &FIELDS,
        ..bare_record("test_game::Mover")
    };
    let mut registry = NativeScriptRegistry::new();
    let err = registry.register_records(core::slice::from_ref(&record), None).unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("reserved script metadata name")),
        "expected a reserved-field-name error, got {err:?}"
    );
}

#[test]
fn duplicate_field_names_are_rejected() {
    static FIELDS: [FieldMeta; 2] = [
        FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: "target",
            asset_type: None,
            kind: FieldKind::NodeRef,
            container: FieldContainer::Single,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
        FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name: "target",
            asset_type: None,
            kind: FieldKind::NodeRef,
            container: FieldContainer::Single,
            attributes: &[],
            former_names: &[],
            children: &[],
            variants: &[],
        },
    ];
    let record = ScriptRecord {
        fields: &FIELDS,
        ..bare_record("test_game::Mover")
    };
    let mut registry = NativeScriptRegistry::new();
    let err = registry.register_records(core::slice::from_ref(&record), None).unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("more than once")),
        "expected a duplicate-field-name error, got {err:?}"
    );
}

// ---- assign_component_type_id seam -----------------------------------------

#[test]
fn assign_component_type_id_fills_the_slot() {
    let records = [mover_record("test_game::Mover")];
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(&records, None).unwrap();

    let id = ScriptTypeId::from_name("test_game::Mover");
    assert!(registry.get(id).unwrap().component_type_id().is_none());
    registry
        .assign_component_type_id(id, ComponentTypeId::from_raw_unchecked(7))
        .unwrap();
    assert_eq!(
        registry.get(id).unwrap().component_type_id(),
        Some(ComponentTypeId::from_raw_unchecked(7))
    );

    // Assigning to an unknown script is a hard error.
    let unknown = ScriptTypeId::from_name("test_game::Ghost");
    let err = registry
        .assign_component_type_id(unknown, ComponentTypeId::from_raw_unchecked(1))
        .unwrap_err();
    assert_eq!(err, RegistryError::NotRegistered { id: unknown });
}

// ---- execution_order, field defaults, layout claims ------------------------

fn register_one(record: &ScriptRecord) -> Result<NativeScriptRegistry, RegistryError> {
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(core::slice::from_ref(record), None)?;
    Ok(registry)
}

fn malformed_reason(err: &RegistryError, needle: &str) -> bool {
    matches!(err, RegistryError::MalformedManifest { reason } if reason.contains(needle))
}

/// [`register_one`] for a record expected to be rejected.
fn register_err(record: &ScriptRecord) -> RegistryError {
    match register_one(record) {
        Ok(_) => panic!("expected registration to fail"),
        Err(err) => err,
    }
}

/// Encode a defaults blob into the `'static` bytes a record borrows. Leaking is
/// what the derive does too: a record's spans live as long as the plugin image.
fn defaults_blob(entries: &[(String, Value)]) -> &'static [u8] {
    let table = entries.iter().cloned().collect::<acacia_binary::Table>();
    Vec::leak(acacia_binary::binary_value::encode_table(&table).unwrap())
}

#[test]
fn execution_order_rides_registration() {
    let record = ScriptRecord {
        execution_order: -7,
        ..mover_record("test_game::Mover")
    };
    let registry = register_one(&record).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert_eq!(entry.execution_order(), -7);

    let registry = register_one(&mover_record("test_game::Neutral")).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Neutral"))
        .unwrap();
    assert_eq!(entry.execution_order(), 0);
}

static DEFAULTED_FIELDS: [FieldMeta; 2] = [
    FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "speed",
        asset_type: None,
        kind: FieldKind::F32,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    },
    FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "tags",
        asset_type: None,
        kind: FieldKind::String,
        container: FieldContainer::List,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    },
];

/// A `bare_record` with the two `DEFAULTED_FIELDS` and the given defaults blob.
fn defaulted_record(blob: &'static [u8]) -> ScriptRecord {
    ScriptRecord {
        fields: &DEFAULTED_FIELDS,
        field_defaults: blob,
        ..bare_record("test_game::Mover")
    }
}

#[test]
fn field_defaults_attach_to_their_declared_fields() {
    let blob = defaults_blob(&[
        (String::from("speed"), Value::Float(1.5)),
        (
            String::from("tags"),
            Value::Array(vec![Value::String(String::from("fast"))]),
        ),
    ]);
    let registry = register_one(&defaulted_record(blob)).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    let by_name = |name: &str| entry.fields().iter().find(|f| f.name == name).unwrap();
    assert_eq!(by_name("speed").default, Some(Value::Float(1.5)));
    assert_eq!(
        by_name("tags").default,
        Some(Value::Array(vec![Value::String(
            String::from("fast")
        )]))
    );
}

#[test]
fn a_field_missing_from_the_defaults_blob_stays_default_free() {
    let blob = defaults_blob(&[(String::from("speed"), Value::Float(0.25))]);
    let registry = register_one(&defaulted_record(blob)).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    let tags = entry.fields().iter().find(|f| f.name == "tags").unwrap();
    assert_eq!(tags.default, None);
}

#[test]
fn a_defaults_key_without_a_declared_field_is_rejected() {
    let blob = defaults_blob(&[(String::from("ghost"), Value::Boolean(true))]);
    let err = register_err(&defaulted_record(blob));
    assert!(
        malformed_reason(&err, "carries unknown key `ghost`"),
        "expected an unknown-defaults-key error, got {err:?}"
    );
}

#[test]
fn a_repeated_defaults_key_is_rejected() {
    // A `Table` holds each key once, so the writer cannot produce this blob:
    // spell out the AVAL bytes of a root table that carries `speed` twice.
    let mut bytes = acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap();
    bytes.truncate(6);
    bytes.push(6); // table
    bytes.extend_from_slice(&2u32.to_le_bytes());
    for value in [1.0f64, 2.0] {
        bytes.extend_from_slice(&5u32.to_le_bytes());
        bytes.extend_from_slice(b"speed");
        bytes.push(2); // float
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let err = register_err(&defaulted_record(Vec::leak(bytes)));
    assert!(
        malformed_reason(
            &err,
            "not a valid payload: byte 29: table keys are duplicate or not strictly sorted"
        ),
        "expected a repeated-defaults-key error, got {err:?}"
    );
}

#[test]
fn an_undecodable_defaults_blob_is_rejected() {
    let err = register_err(&defaulted_record(b"not an aval payload"));
    assert!(
        malformed_reason(&err, "not a valid payload"),
        "expected an undecodable-blob error, got {err:?}"
    );
}

#[test]
fn a_default_of_the_wrong_kind_is_rejected() {
    let blob = defaults_blob(&[(
        String::from("speed"),
        Value::String(String::from("fast")),
    )]);
    let err = register_err(&defaulted_record(blob));
    assert!(
        malformed_reason(&err, "default for field `speed` does not fit its declared kind"),
        "expected a kind-mismatch error, got {err:?}"
    );
}

static REF_FIELD: [FieldMeta; 1] = [FieldMeta {
    replication: acacia_script_fields::ReplicationPolicy::NONE,
    name: "target",
    asset_type: None,
    kind: FieldKind::NodeRef,
    container: FieldContainer::Single,
    attributes: &[],
    former_names: &[],
    children: &[],
    variants: &[],
}];

/// A `bare_record` with the single `REF_FIELD` reference and the given defaults.
fn ref_record(blob: &'static [u8]) -> ScriptRecord {
    ScriptRecord {
        fields: &REF_FIELD,
        field_defaults: blob,
        ..bare_record("test_game::Mover")
    }
}

#[test]
fn a_reference_default_tolerates_ascii_padding_only() {
    let uuid = "0b7ff2b4-3d2f-4c62-9e3a-6f5f2c1a9d84";
    let spaced = defaults_blob(&[(
        String::from("target"),
        Value::String(format!(" {uuid} ")),
    )]);
    register_one(&ref_record(spaced)).unwrap();

    // A no-break space rides into `Uuid::parse_str`, which rejects it.
    let padded = defaults_blob(&[(
        String::from("target"),
        Value::String(format!("\u{a0}{uuid}")),
    )]);
    let err = register_err(&ref_record(padded));
    assert!(
        malformed_reason(&err, "default for field `target` does not fit its declared kind"),
        "expected a reference-UUID error, got {err:?}"
    );
}

static CLAIMED_RESOURCE: [AccessName; 1] = ["test_game::Clock"];

/// A `bare_record` declaring `resource_read(test_game::Clock)` with the given
/// layout claims.
fn claiming_record(claims: &'static [LayoutClaim]) -> ScriptRecord {
    ScriptRecord {
        resource_reads: &CLAIMED_RESOURCE,
        layout_claims: claims,
        ..bare_record("test_game::Mover")
    }
}

#[test]
fn layout_claims_ride_registration() {
    static CLAIMS: [LayoutClaim; 1] = [LayoutClaim {
        name: "test_game::Clock",
        axis: CLAIM_AXIS_RESOURCE_READ,
        size: 16,
        align: 8,
    }];
    let registry = register_one(&claiming_record(&CLAIMS)).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert_eq!(
        entry.layout_claims(),
        [DeclaredLayoutClaim {
            name: String::from("test_game::Clock"),
            axis: AccessAxis::ResourceRead,
            size: 16,
            align: 8,
        }]
    );
}

#[test]
fn a_claim_on_an_undeclared_name_is_rejected() {
    static CLAIMS: [LayoutClaim; 1] = [LayoutClaim {
        name: "test_game::Ghost",
        axis: CLAIM_AXIS_RESOURCE_READ,
        size: 8,
        align: 8,
    }];
    let err = register_err(&claiming_record(&CLAIMS));
    assert!(
        malformed_reason(&err, "does not declare"),
        "expected an undeclared-claim error, got {err:?}"
    );
}

#[test]
fn a_claim_with_an_unknown_axis_is_rejected() {
    static CLAIMS: [LayoutClaim; 1] = [LayoutClaim {
        name: "test_game::Clock",
        axis: 9,
        size: 8,
        align: 8,
    }];
    let err = register_err(&claiming_record(&CLAIMS));
    assert!(
        malformed_reason(&err, "unknown axis 9"),
        "expected an unknown-axis error, got {err:?}"
    );
}

#[test]
fn a_repeated_claim_is_rejected() {
    static CLAIMS: [LayoutClaim; 2] = [
        LayoutClaim {
            name: "test_game::Clock",
            axis: CLAIM_AXIS_RESOURCE_READ,
            size: 16,
            align: 8,
        },
        LayoutClaim {
            name: "test_game::Clock",
            axis: CLAIM_AXIS_RESOURCE_READ,
            size: 16,
            align: 8,
        },
    ];
    let err = register_err(&claiming_record(&CLAIMS));
    assert!(
        malformed_reason(&err, "more than once"),
        "expected a repeated-claim error, got {err:?}"
    );
}

#[test]
fn former_names_reach_the_host_and_claimed_ones_are_rejected() {
    fn renamed(former_names: &'static [&'static str]) -> ScriptRecord {
        let meta = |name, former_names| FieldMeta {
            replication: acacia_script_fields::ReplicationPolicy::NONE,
            name,
            asset_type: None,
            kind: FieldKind::F32,
            container: FieldContainer::Single,
            attributes: &[],
            former_names,
            children: &[],
            variants: &[],
        };
        ScriptRecord {
            fields: alloc::boxed::Box::leak(alloc::boxed::Box::new([
                meta("speed", former_names),
                meta("target", &[]),
            ])),
            ..bare_record("test_game::Mover")
        }
    }
    let registry = register_one(&renamed(&["pace", "velocity"])).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert_eq!(entry.fields()[0].former_names, ["pace", "velocity"]);
    assert!(entry.fields()[1].former_names.is_empty());

    for (former_names, needle) in [
        (&[""][..], "empty former name"),
        (&["__acacia"], "reserved"),
        (&["target"], "another field's name"),
        (&["speed"], "another field's name"),
        (&["pace", "pace"], "more than once"),
    ] {
        let err = register_err(&renamed(former_names));
        assert!(
            malformed_reason(&err, needle),
            "expected {needle:?} for {former_names:?}, got {err:?}"
        );
    }
}
