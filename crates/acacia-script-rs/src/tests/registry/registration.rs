#[test]
fn round_trip_registers_and_thunks_work() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` outlives the call; all pointers/thunks are valid.
    unsafe { registry.register_manifest(&m, None) }.expect("registration should succeed");

    assert_eq!(registry.len(), 1);
    let id = ScriptTypeId::from_name("test_game::Mover");
    assert!(registry.contains(id));

    let entry = registry.get(id).unwrap();
    assert_eq!(entry.name().as_str(), "test_game::Mover");
    assert_eq!(entry.type_id(), id);
    assert!(entry.callback_mask().has(CallbackMask::CB_UPDATE));
    assert!(!entry.callback_mask().has(CallbackMask::CB_START));
    assert!(entry.callback(Callback::Update).is_some());
    assert!(entry.callback(Callback::Start).is_none());
    assert!(entry.is_exclusive());
    assert!(entry.component_type_id().is_none());

    // Drive the thunks end to end: construct, update twice, read, drop.
    let mut slot = MaybeUninit::<Mover>::uninit();
    let p = slot.as_mut_ptr().cast::<c_void>();
    // The thunks under test ignore the context; back it with leaked storage so
    // its raw pointers stay valid for the duration of the test.
    let world: &'static mut World = Box::leak(Box::new(World::new()));
    let seams: &'static ScriptSeams = Box::leak(Box::new(ScriptSeams::default()));
    let mut cx = ScriptCtx::new(Entity::new(1, 1), 0.016, 0.02, 0.0, world, seams);
    // SAFETY: `p` is aligned, Mover-sized storage; construct initializes it,
    // the update thunk mutates it, then drop tears it down exactly once.
    unsafe {
        (entry.construct())(p);
        (entry.callback(Callback::Update).unwrap())(p, &mut cx);
        (entry.callback(Callback::Update).unwrap())(p, &mut cx);
        let ticks = (*slot.as_ptr()).ticks;
        assert_eq!(ticks, 2, "update thunk must mutate the instance");
        (entry.deserialize())(p, core::ptr::null(), 0);
        (entry.drop_in_place())(p);
    }
}

#[test]
fn size_and_align_recorded_correctly() {
    #[derive(Default, Clone)]
    struct Bulky {
        _a: u64,
        _b: [u8; 5],
    }
    unsafe extern "C" fn ctor(dst: *mut c_void) {
        dst.cast::<Bulky>().write(Bulky::default());
    }
    unsafe extern "C" fn dtor(inst: *mut c_void) {
        core::ptr::drop_in_place(inst.cast::<Bulky>());
    }
    unsafe extern "C" fn cln(src: *const c_void, dst: *mut c_void) {
        dst.cast::<Bulky>().write((*src.cast::<Bulky>()).clone());
    }
    unsafe extern "C" fn de(_: *mut c_void, _: *const u8, _: usize) -> DeserializeStatus {
        DeserializeStatus::OK
    }

    let name = "test_game::Bulky";
    let record = ScriptRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        size: size_of::<Bulky>(),
        align: align_of::<Bulky>(),
        construct: ctor,
        drop_in_place: dtor,
        clone: cln,
        deserialize: de,
        ..bare_record("test_game::Bulky")
    };
    let records = [record];
    let m = manifest(&records);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, None) }.unwrap();

    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Bulky"))
        .unwrap();
    assert_eq!(entry.size(), size_of::<Bulky>());
    assert_eq!(entry.align(), align_of::<Bulky>());
    // Sanity: Bulky differs from Mover so this is a real check.
    assert_ne!(entry.size(), size_of::<Mover>());
}

// ---- Mask / thunk agreement (both directions) ------------------------------

#[test]
fn mask_bit_without_thunk_is_rejected() {
    // Mask declares Update, but the update slot is null.
    let mut record = bare_record("test_game::Mover");
    record.callback_mask = CallbackMask::CB_UPDATE;
    // (update slot left None)
    let records = [record];
    let m = manifest(&records);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert_eq!(
        err,
        RegistryError::MaskThunkMismatch {
            script: "test_game::Mover".to_owned(),
            callback: Callback::Update,
            mask_declares: true,
            thunk_present: false,
        }
    );
    assert!(registry.is_empty());
    let msg = err.to_string();
    assert!(msg.contains("Update") && msg.contains("null"), "{msg}");
}

#[test]
fn thunk_without_mask_bit_is_rejected() {
    // The update slot is set, but the mask does not declare Update.
    let mut record = bare_record("test_game::Mover");
    record.update = Some(mover_update);
    record.callback_mask = CallbackMask::NONE.0;
    let records = [record];
    let m = manifest(&records);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert_eq!(
        err,
        RegistryError::MaskThunkMismatch {
            script: "test_game::Mover".to_owned(),
            callback: Callback::Update,
            mask_declares: false,
            thunk_present: true,
        }
    );
    let msg = err.to_string();
    assert!(msg.contains("provides a Update thunk"), "{msg}");
}

#[test]
fn zero_callback_script_registers() {
    let records = [bare_record("test_game::Holder")];
    let m = manifest(&records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, None) }.unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Holder"))
        .unwrap();
    assert_eq!(entry.callback_mask(), CallbackMask::NONE);
    for cb in Callback::ALL {
        assert!(entry.callback(cb).is_none());
    }
}

// ---- Duplicate detection (names both claimants) ----------------------------

#[test]
fn duplicate_in_one_manifest_names_both() {
    let records = [
        mover_record("test_game::Mover"),
        mover_record("test_game::Mover"),
    ];
    let m = manifest(&records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    let id = ScriptTypeId::from_name("test_game::Mover");
    assert_eq!(
        err,
        RegistryError::DuplicateScript {
            id,
            first: "test_game::Mover".to_owned(),
            second: "test_game::Mover".to_owned(),
        }
    );
    // All-or-nothing: the first record must not have been registered either.
    assert!(registry.is_empty());
    let msg = err.to_string();
    assert!(
        msg.contains("test_game::Mover") && msg.contains(&id.0.to_string()),
        "{msg}"
    );
}

#[test]
fn duplicate_across_manifests_names_the_prior_claimant() {
    let first = [mover_record("test_game::Mover")];
    let m1 = manifest(&first);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m1, None) }.unwrap();

    let second = [mover_record("test_game::Mover")];
    let m2 = manifest(&second);
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m2, None) }.unwrap_err();
    match err {
        RegistryError::DuplicateScript { first, second, .. } => {
            assert_eq!(first, "test_game::Mover");
            assert_eq!(second, "test_game::Mover");
        }
        other => panic!("expected DuplicateScript, got {other:?}"),
    }
    // The originally-registered script survives the failed second attempt.
    assert_eq!(registry.len(), 1);
}

// ---- Foreign (cross-language) collision seam -------------------------------

#[test]
fn foreign_collision_names_both_languages() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);
    let rust_id = ScriptTypeId::from_name("test_game::Mover");

    // Simulate the managed store already owning this id under a C# name.
    let mut foreign = ForeignClaimTable::new();
    foreign.insert(
        rust_id,
        ForeignClaim {
            name: "TestGame.Mover".to_owned(),
            language: "C#",
        },
    );

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, Some(&foreign)) }.unwrap_err();
    assert_eq!(
        err,
        RegistryError::ForeignCollision {
            id: rust_id,
            rust_name: "test_game::Mover".to_owned(),
            foreign_name: "TestGame.Mover".to_owned(),
            foreign_language: "C#",
        }
    );
    assert!(registry.is_empty());
    let msg = err.to_string();
    assert!(
        msg.contains("test_game::Mover") && msg.contains("TestGame.Mover") && msg.contains("C#"),
        "{msg}"
    );
}

#[test]
fn foreign_check_allows_unrelated_ids() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);

    let mut foreign = ForeignClaimTable::new();
    foreign.claim_csharp("SomeOther.Script"); // unrelated id
    assert_eq!(foreign.len(), 1);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, Some(&foreign)) }.expect("no collision");
    assert_eq!(registry.len(), 1);
}

#[test]
fn foreign_seam_accepts_a_closure() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);
    let rust_id = ScriptTypeId::from_name("test_game::Mover");

    // The seam is any Fn(ScriptTypeId) -> Option<ForeignClaim>.
    let seam = move |id: ScriptTypeId| {
        (id == rust_id).then(|| ForeignClaim {
            name: "TestGame.Mover".to_owned(),
            language: "C#",
        })
    };

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, Some(&seam)) }.unwrap_err();
    assert!(matches!(err, RegistryError::ForeignCollision { .. }));
}

// ---- Name validation, ABI version, malformed pointers ----------------------

#[test]
fn invalid_name_is_rejected() {
    // "Player" is a single segment, not `<crate>::<TypeIdent>`.
    let records = [mover_record("Player")];
    let m = manifest(&records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert_eq!(
        err,
        RegistryError::InvalidName {
            raw: "Player".to_owned(),
            source: ScriptNameError::NotTwoSegments { found: 1 },
        }
    );
}

#[test]
fn abi_revision_mismatch_is_rejected() {
    let m = ScriptManifest {
        abi_revision: u32::MAX,
        record_count: 0,
        records: core::ptr::null(),
        data_record_count: 0,
        data_records: core::ptr::null(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: empty manifest; not dereferenced.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert_eq!(
        err,
        RegistryError::AbiRevisionMismatch {
            expected: SCRIPT_ABI_REVISION,
            found: u32::MAX,
        }
    );
    assert!(registry.is_empty());

    // The rejection is only actionable if its text keeps both revisions - they
    // are the evidence - and names the remedy. The revision is a fingerprint
    // with no ordering, so the remedy must hold whichever side is stale.
    let message = err.to_string();
    assert!(
        message.contains(&format!("{SCRIPT_ABI_REVISION:#010x}")),
        "{message}"
    );
    assert!(message.contains(&format!("{:#010x}", u32::MAX)), "{message}");
    assert!(message.contains("rebuild"), "{message}");
    assert!(message.contains("acacia CLI"), "{message}");
}

#[test]
fn empty_manifest_registers_nothing() {
    let m = ScriptManifest::EMPTY;
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: empty manifest; records not dereferenced.
    unsafe { registry.register_manifest(&m, None) }.unwrap();
    assert!(registry.is_empty());
}

#[test]
fn null_records_with_positive_count_is_malformed() {
    let m = ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: 1,
        records: core::ptr::null(),
        data_record_count: 0,
        data_records: core::ptr::null(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: the null records pointer is checked before any deref.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert!(matches!(err, RegistryError::MalformedManifest { .. }));
}

// ---- Declared-access lists -------------------------------------------------

#[test]
fn access_lists_default_empty() {
    let records = [mover_record("test_game::Mover")];
    let m = manifest(&records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    unsafe { registry.register_manifest(&m, None) }.unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert!(entry.component_reads().is_empty());
    assert!(entry.component_writes().is_empty());
    assert!(entry.resource_reads().is_empty());
    assert!(entry.resource_writes().is_empty());
    assert!(entry.is_exclusive());
}

#[test]
fn populated_access_lists_are_read() {
    const T3D: &str = "Transform3D";
    const VEL: &str = "Velocity";
    const PHYS: &str = "PhysicsWorld";
    let reads = [
        AccessName {
            ptr: T3D.as_ptr(),
            len: T3D.len(),
        },
        AccessName {
            ptr: VEL.as_ptr(),
            len: VEL.len(),
        },
    ];
    let res_writes = [AccessName {
        ptr: PHYS.as_ptr(),
        len: PHYS.len(),
    }];

    let mut record = mover_record("test_game::Mover");
    record.component_reads = AccessList {
        names: reads.as_ptr(),
        count: reads.len(),
    };
    record.resource_writes = AccessList {
        names: res_writes.as_ptr(),
        count: res_writes.len(),
    };
    let records = [record];
    let m = manifest(&records);

    let mut registry = NativeScriptRegistry::new();
    // SAFETY: reads/res_writes outlive the call; pointers valid.
    unsafe { registry.register_manifest(&m, None) }.unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    assert_eq!(entry.component_reads(), ["Transform3D", "Velocity"]);
    assert_eq!(entry.component_writes(), &[] as &[String]);
    assert_eq!(entry.resource_reads(), &[] as &[String]);
    assert_eq!(entry.resource_writes(), ["PhysicsWorld"]);
    assert!(!entry.is_exclusive());
}

// ---- All-or-nothing on a bad later record ----------------------------------

#[test]
fn bad_second_record_registers_nothing() {
    let records = [
        mover_record("test_game::Good"),
        mover_record("BadName"), // invalid: one segment
    ];
    let m = manifest(&records);
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert!(matches!(err, RegistryError::InvalidName { .. }));
    // The good first record must not have leaked into the registry.
    assert!(registry.is_empty());
}

// ---- Drop thunk actually runs the destructor -------------------------------

static DROP_SPY_COUNT: AtomicUsize = AtomicUsize::new(0);
