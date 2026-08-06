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
