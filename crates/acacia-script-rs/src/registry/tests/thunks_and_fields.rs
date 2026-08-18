#[derive(Default, Clone)]
struct DropSpy {
    _armed: bool,
}

impl Drop for DropSpy {
    fn drop(&mut self) {
        DROP_SPY_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn drop_thunk_runs_destructor() {
    unsafe extern "C" fn ctor(dst: *mut c_void) {
        dst.cast::<DropSpy>().write(DropSpy::default());
    }
    unsafe extern "C" fn dtor(inst: *mut c_void) {
        std::ptr::drop_in_place(inst.cast::<DropSpy>());
    }
    unsafe extern "C" fn cln(src: *const c_void, dst: *mut c_void) {
        dst.cast::<DropSpy>()
            .write((*src.cast::<DropSpy>()).clone());
    }
    unsafe extern "C" fn de(_: *mut c_void, _: *const u8, _: usize) -> DeserializeStatus {
        DeserializeStatus::OK
    }

    let name = "test_game::DropSpy";
    let record = ScriptRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        size: size_of::<DropSpy>(),
        align: align_of::<DropSpy>(),
        construct: ctor,
        drop_in_place: dtor,
        clone: cln,
        deserialize: de,
        ..bare_record("test_game::DropSpy")
    };
    let records = [record];
    let m = manifest(&records);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, None) }.unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::DropSpy"))
        .unwrap();

    let before = DROP_SPY_COUNT.load(Ordering::SeqCst);
    let mut slot = MaybeUninit::<DropSpy>::uninit();
    let p = slot.as_mut_ptr().cast::<c_void>();
    // SAFETY: construct then drop exactly once through the recorded thunks.
    unsafe {
        (entry.construct())(p);
        (entry.drop_in_place())(p);
    }
    assert_eq!(DROP_SPY_COUNT.load(Ordering::SeqCst), before + 1);
}

// ---- Clone thunk deep-copies heap-owning state -----------------------------

static CLONE_DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

/// A heap-owning script whose `Drop` bumps a counter, so a clone that shares
/// (rather than deep-copies) the allocation would double-free and skew the count.
#[derive(Default, Clone)]
struct Heapy {
    tag: String,
}

impl Drop for Heapy {
    fn drop(&mut self) {
        CLONE_DROP_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn clone_thunk_deep_copies_and_is_independent() {
    unsafe extern "C" fn ctor(dst: *mut c_void) {
        dst.cast::<Heapy>().write(Heapy::default());
    }
    unsafe extern "C" fn dtor(inst: *mut c_void) {
        std::ptr::drop_in_place(inst.cast::<Heapy>());
    }
    unsafe extern "C" fn cln(src: *const c_void, dst: *mut c_void) {
        dst.cast::<Heapy>().write((*src.cast::<Heapy>()).clone());
    }
    unsafe extern "C" fn de(_: *mut c_void, _: *const u8, _: usize) -> DeserializeStatus {
        DeserializeStatus::OK
    }

    let name = "test_game::Heapy";
    let record = ScriptRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        size: size_of::<Heapy>(),
        align: align_of::<Heapy>(),
        construct: ctor,
        drop_in_place: dtor,
        clone: cln,
        deserialize: de,
        ..bare_record("test_game::Heapy")
    };
    let records = [record];
    let m = manifest(&records);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, None) }.unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Heapy"))
        .unwrap();

    CLONE_DROP_COUNT.store(0, Ordering::SeqCst);
    let mut src = MaybeUninit::<Heapy>::uninit();
    let mut dst = MaybeUninit::<Heapy>::uninit();
    let sp = src.as_mut_ptr().cast::<c_void>();
    let dp = dst.as_mut_ptr().cast::<c_void>();
    // SAFETY: construct `src`, seed its heap string, deep-clone into `dst`,
    // mutate each independently, then drop both exactly once.
    unsafe {
        (entry.construct())(sp);
        (*src.as_mut_ptr()).tag.push_str("original");
        (entry.clone_thunk())(sp.cast_const(), dp);

        // The clone owns an independent allocation: mutating one leaves the other.
        (*src.as_mut_ptr()).tag.push_str("-mutated");
        assert_eq!((*dst.as_ptr()).tag, "original");
        assert_eq!((*src.as_ptr()).tag, "original-mutated");

        (entry.drop_in_place())(sp);
        (entry.drop_in_place())(dp);
    }
    // Two live values, dropped once each: exactly two Drops and no double-free
    // (which, under a shared allocation, would either abort or leave a leaked
    // count. The exact `2` proves independent ownership).
    assert_eq!(CLONE_DROP_COUNT.load(Ordering::SeqCst), 2);
}

// ---- Authored-field metadata -----------------------------------------------

#[test]
fn field_metadata_round_trips_through_the_registry() {
    // A record advertising three authored fields exactly as the derive emits
    // them - including a `Vec<Vec3>`, which rides as the element kind plus the
    // list flag. The registry mirrors runtime schema without materializing
    // defaults.
    static FIELDS: [FieldMeta; 3] = [
        FieldMeta {
            name_ptr: b"speed".as_ptr(),
            name_len: 5,
            kind: FieldKind::F32 as u32,
            flags: 0,
        },
        FieldMeta {
            name_ptr: b"target".as_ptr(),
            name_len: 6,
            kind: FieldKind::NodeRef as u32,
            flags: 0,
        },
        FieldMeta {
            name_ptr: b"waypoints".as_ptr(),
            name_len: 9,
            kind: FieldKind::Vec3 as u32,
            flags: FIELD_FLAG_LIST,
        },
    ];
    let record = ScriptRecord {
        fields: FIELDS.as_ptr(),
        field_count: FIELDS.len(),
        ..bare_record("test_game::Mover")
    };
    let m = manifest(std::slice::from_ref(&record));
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call; fields outlive it.
    unsafe { registry.register_manifest(&m, None) }.unwrap();

    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    let fields = entry.fields();
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0].name, "speed");
    assert_eq!(fields[0].kind, FieldKind::F32);
    assert!(!fields[0].list);
    assert_eq!(fields[1].name, "target");
    assert_eq!(fields[1].kind, FieldKind::NodeRef);
    assert!(!fields[1].list);
    // The list field keeps its element kind and adds the arity, so a consumer
    // that only understands kinds still reads `Vec3` here.
    assert_eq!(fields[2].name, "waypoints");
    assert_eq!(fields[2].kind, FieldKind::Vec3);
    assert!(fields[2].list);
}

#[test]
fn an_unknown_field_flag_is_rejected() {
    // A flag bit this revision does not define must be refused rather than
    // dropped: the plugin meant something by it that the host cannot honour.
    static BAD_FIELDS: [FieldMeta; 1] = [FieldMeta {
        name_ptr: b"mystery".as_ptr(),
        name_len: 7,
        kind: FieldKind::Bool as u32,
        flags: 0b1010,
    }];
    let record = ScriptRecord {
        fields: BAD_FIELDS.as_ptr(),
        field_count: BAD_FIELDS.len(),
        ..bare_record("test_game::Mover")
    };
    let m = manifest(std::slice::from_ref(&record));
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("unknown field flags 0xa")),
        "expected an unknown-field-flags error, got {err:?}"
    );
}

#[test]
fn field_metadata_is_absent_when_a_script_has_no_fields() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, None) }.unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert!(entry.fields().is_empty());
}

#[test]
fn an_unknown_field_kind_is_rejected() {
    // A discriminant past the last known kind must be refused, not transmuted.
    static BAD_FIELDS: [FieldMeta; 1] = [FieldMeta {
        name_ptr: b"mystery".as_ptr(),
        name_len: 7,
        kind: 9999,
        flags: 0,
    }];
    let record = ScriptRecord {
        fields: BAD_FIELDS.as_ptr(),
        field_count: BAD_FIELDS.len(),
        ..bare_record("test_game::Mover")
    };
    let m = manifest(std::slice::from_ref(&record));
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("unknown field kind 9999")),
        "expected an unknown-field-kind error, got {err:?}"
    );
}

#[test]
fn empty_field_name_is_rejected() {
    let fields = [FieldMeta {
        name_ptr: b"".as_ptr(),
        name_len: 0,
        kind: FieldKind::Bool as u32,
        flags: 0,
    }];
    let record = ScriptRecord {
        fields: fields.as_ptr(),
        field_count: fields.len(),
        ..bare_record("test_game::Mover")
    };
    let m = manifest(std::slice::from_ref(&record));
    let mut registry = NativeScriptRegistry::new();
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("empty authored field name")),
        "expected an empty-field-name error, got {err:?}"
    );
}

#[test]
fn reserved_metadata_field_name_is_rejected() {
    let fields = [FieldMeta {
        name_ptr: b"__acacia".as_ptr(),
        name_len: 8,
        kind: FieldKind::Bool as u32,
        flags: 0,
    }];
    let record = ScriptRecord {
        fields: fields.as_ptr(),
        field_count: fields.len(),
        ..bare_record("test_game::Mover")
    };
    let m = manifest(std::slice::from_ref(&record));
    let mut registry = NativeScriptRegistry::new();
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("reserved script metadata name")),
        "expected a reserved-field-name error, got {err:?}"
    );
}

#[test]
fn duplicate_field_names_are_rejected() {
    let fields = [
        FieldMeta {
            name_ptr: b"target".as_ptr(),
            name_len: 6,
            kind: FieldKind::NodeRef as u32,
            flags: 0,
        },
        FieldMeta {
            name_ptr: b"target".as_ptr(),
            name_len: 6,
            kind: FieldKind::NodeRef as u32,
            flags: 0,
        },
    ];
    let record = ScriptRecord {
        fields: fields.as_ptr(),
        field_count: fields.len(),
        ..bare_record("test_game::Mover")
    };
    let m = manifest(std::slice::from_ref(&record));
    let mut registry = NativeScriptRegistry::new();
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert!(
        matches!(&err, RegistryError::MalformedManifest { reason } if reason.contains("more than once")),
        "expected a duplicate-field-name error, got {err:?}"
    );
}

// ---- assign_component_type_id seam -----------------------------------------

#[test]
fn assign_component_type_id_fills_the_slot() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, None) }.unwrap();

    let id = ScriptTypeId::from_name("test_game::Mover");
    assert!(registry.get(id).unwrap().component_type_id().is_none());
    registry
        .assign_component_type_id(id, ComponentTypeId(7))
        .unwrap();
    assert_eq!(
        registry.get(id).unwrap().component_type_id(),
        Some(ComponentTypeId(7))
    );

    // Assigning to an unknown script is a hard error.
    let unknown = ScriptTypeId::from_name("test_game::Ghost");
    let err = registry
        .assign_component_type_id(unknown, ComponentTypeId(1))
        .unwrap_err();
    assert_eq!(err, RegistryError::NotRegistered { id: unknown });
}

// ---- execution_order, field defaults, layout claims ------------------------

fn register_one(record: &ScriptRecord) -> Result<NativeScriptRegistry, RegistryError> {
    let m = manifest(std::slice::from_ref(record));
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: the record's pointers are all valid for the duration of the call.
    unsafe { registry.register_manifest(&m, None) }?;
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
        name_ptr: b"speed".as_ptr(),
        name_len: 5,
        kind: FieldKind::F32 as u32,
        flags: 0,
    },
    FieldMeta {
        name_ptr: b"tags".as_ptr(),
        name_len: 4,
        kind: FieldKind::String as u32,
        flags: FIELD_FLAG_LIST,
    },
];

/// A `bare_record` with the two `DEFAULTED_FIELDS` and the given defaults blob.
fn defaulted_record(blob: &[u8]) -> ScriptRecord {
    ScriptRecord {
        fields: DEFAULTED_FIELDS.as_ptr(),
        field_count: DEFAULTED_FIELDS.len(),
        field_defaults: blob.as_ptr(),
        field_defaults_len: blob.len(),
        ..bare_record("test_game::Mover")
    }
}

#[test]
fn field_defaults_attach_to_their_declared_fields() {
    let blob = encode_fields(&[
        (String::from("speed"), AuthoredValue::Float(1.5)),
        (
            String::from("tags"),
            AuthoredValue::Array(vec![AuthoredValue::Str(String::from("fast"))]),
        ),
    ]);
    let registry = register_one(&defaulted_record(&blob)).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    let by_name = |name: &str| entry.fields().iter().find(|f| f.name == name).unwrap();
    assert_eq!(by_name("speed").default, Some(AuthoredValue::Float(1.5)));
    assert_eq!(
        by_name("tags").default,
        Some(AuthoredValue::Array(vec![AuthoredValue::Str(
            String::from("fast")
        )]))
    );
}

#[test]
fn a_field_missing_from_the_defaults_blob_stays_default_free() {
    let blob = encode_fields(&[(String::from("speed"), AuthoredValue::Float(0.25))]);
    let registry = register_one(&defaulted_record(&blob)).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    let tags = entry.fields().iter().find(|f| f.name == "tags").unwrap();
    assert_eq!(tags.default, None);
}

#[test]
fn a_defaults_key_without_a_declared_field_is_rejected() {
    let blob = encode_fields(&[(String::from("ghost"), AuthoredValue::Bool(true))]);
    let err = register_err(&defaulted_record(&blob));
    assert!(
        malformed_reason(&err, "carries unknown key `ghost`"),
        "expected an unknown-defaults-key error, got {err:?}"
    );
}

#[test]
fn a_repeated_defaults_key_is_rejected() {
    let blob = encode_fields(&[
        (String::from("speed"), AuthoredValue::Float(1.0)),
        (String::from("speed"), AuthoredValue::Float(2.0)),
    ]);
    let err = register_err(&defaulted_record(&blob));
    assert!(
        malformed_reason(&err, "repeats the key `speed`"),
        "expected a repeated-defaults-key error, got {err:?}"
    );
}

#[test]
fn an_undecodable_defaults_blob_is_rejected() {
    let err = register_err(&defaulted_record(b"not a tlv payload"));
    assert!(
        malformed_reason(&err, "not a valid payload"),
        "expected an undecodable-blob error, got {err:?}"
    );
}

#[test]
fn a_default_of_the_wrong_kind_is_rejected() {
    let blob = encode_fields(&[(
        String::from("speed"),
        AuthoredValue::Str(String::from("fast")),
    )]);
    let err = register_err(&defaulted_record(&blob));
    assert!(
        malformed_reason(&err, "default for field `speed` does not fit its declared kind"),
        "expected a kind-mismatch error, got {err:?}"
    );
}

static REF_FIELD: [FieldMeta; 1] = [FieldMeta {
    name_ptr: b"target".as_ptr(),
    name_len: 6,
    kind: FieldKind::NodeRef as u32,
    flags: 0,
}];

/// A `bare_record` with the single `REF_FIELD` reference and the given defaults.
fn ref_record(blob: &[u8]) -> ScriptRecord {
    ScriptRecord {
        fields: REF_FIELD.as_ptr(),
        field_count: REF_FIELD.len(),
        field_defaults: blob.as_ptr(),
        field_defaults_len: blob.len(),
        ..bare_record("test_game::Mover")
    }
}

#[test]
fn a_reference_default_tolerates_ascii_padding_only() {
    let uuid = "0b7ff2b4-3d2f-4c62-9e3a-6f5f2c1a9d84";
    let spaced = encode_fields(&[(
        String::from("target"),
        AuthoredValue::Str(format!(" {uuid} ")),
    )]);
    register_one(&ref_record(&spaced)).unwrap();

    // A no-break space rides into `Uuid::parse_str`, which rejects it.
    let padded = encode_fields(&[(
        String::from("target"),
        AuthoredValue::Str(format!("\u{a0}{uuid}")),
    )]);
    let err = register_err(&ref_record(&padded));
    assert!(
        malformed_reason(&err, "default for field `target` does not fit its declared kind"),
        "expected a reference-UUID error, got {err:?}"
    );
}

static CLAIMED_RESOURCE: [AccessName; 1] = [AccessName {
    ptr: b"test_game::Clock".as_ptr(),
    len: 16,
}];

/// A `bare_record` declaring `resource_read(test_game::Clock)` with the given
/// layout claims.
fn claiming_record(claims: &'static [LayoutClaim]) -> ScriptRecord {
    ScriptRecord {
        resource_reads: AccessList {
            names: CLAIMED_RESOURCE.as_ptr(),
            count: CLAIMED_RESOURCE.len(),
        },
        layout_claims: claims.as_ptr(),
        layout_claim_count: claims.len(),
        ..bare_record("test_game::Mover")
    }
}

#[test]
fn layout_claims_ride_registration() {
    static CLAIMS: [LayoutClaim; 1] = [LayoutClaim {
        name: AccessName {
            ptr: b"test_game::Clock".as_ptr(),
            len: 16,
        },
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
        name: AccessName {
            ptr: b"test_game::Ghost".as_ptr(),
            len: 16,
        },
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
        name: AccessName {
            ptr: b"test_game::Clock".as_ptr(),
            len: 16,
        },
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
            name: AccessName {
                ptr: b"test_game::Clock".as_ptr(),
                len: 16,
            },
            axis: CLAIM_AXIS_RESOURCE_READ,
            size: 16,
            align: 8,
        },
        LayoutClaim {
            name: AccessName {
                ptr: b"test_game::Clock".as_ptr(),
                len: 16,
            },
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
