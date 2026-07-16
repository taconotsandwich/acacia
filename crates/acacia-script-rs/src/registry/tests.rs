//! Registry tests: a manifest is built in-test with hand-written thunks over a
//! real test struct, then round-tripped through the registry. Validation
//! failures (mask/thunk mismatch both directions, invalid name, duplicates,
//! foreign collisions, ABI mismatch, malformed pointers) are all exercised.

use std::mem::{align_of, size_of, MaybeUninit};
use std::sync::atomic::{AtomicUsize, Ordering};

use core::ffi::c_void;

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::{CallbackMask, ScriptTypeId};

use super::*;
use crate::abi::{
    AccessList, AccessName, DeserializeStatus, FieldKind, FieldMeta, ScriptManifest, ScriptRecord,
    SCRIPT_ABI_VERSION,
};
use crate::callbacks::Update;
use crate::ctx::{ComponentIds, ScriptCtx};
use crate::mask::Callback;

// ---- A real test script and its hand-written ABI thunks --------------------

#[derive(Default, Clone)]
struct Mover {
    ticks: u32,
}

impl Update for Mover {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
    }
}

unsafe extern "C" fn mover_construct(dst: *mut c_void) {
    dst.cast::<Mover>().write(Mover::default());
}

unsafe extern "C" fn mover_drop(inst: *mut c_void) {
    std::ptr::drop_in_place(inst.cast::<Mover>());
}

unsafe extern "C" fn mover_clone(src: *const c_void, dst: *mut c_void) {
    dst.cast::<Mover>().write((*src.cast::<Mover>()).clone());
}

unsafe extern "C" fn mover_deserialize(
    _inst: *mut c_void,
    _payload: *const u8,
    _payload_len: usize,
) -> DeserializeStatus {
    DeserializeStatus::OK
}

// A callback thunk: `C-unwind` to match `CallbackThunk` (so a script panic can
// unwind to the host's `catch_unwind` rather than abort). The always-present
// construct/drop/deserialize thunks above stay `extern "C"`.
unsafe extern "C-unwind" fn mover_update(inst: *mut c_void, ctx: *mut ScriptCtx) {
    (*inst.cast::<Mover>()).update(&mut *ctx);
}

/// A default record with *no* callbacks; callers set mask/slots as needed.
fn bare_record(name: &'static str) -> ScriptRecord {
    ScriptRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        callback_mask: CallbackMask::NONE.0,
        size: size_of::<Mover>(),
        align: align_of::<Mover>(),
        construct: mover_construct,
        drop_in_place: mover_drop,
        clone: mover_clone,
        deserialize: mover_deserialize,
        awake: None,
        on_enable: None,
        start: None,
        update: None,
        fixed_update: None,
        late_update: None,
        on_disable: None,
        on_destroy: None,
        component_reads: AccessList::EMPTY,
        component_writes: AccessList::EMPTY,
        resource_reads: AccessList::EMPTY,
        resource_writes: AccessList::EMPTY,
        fields: std::ptr::null(),
        field_count: 0,
        default_fields_ptr: std::ptr::null(),
        default_fields_len: 0,
    }
}

/// An update-only Mover record for `name`.
fn mover_record(name: &'static str) -> ScriptRecord {
    ScriptRecord {
        callback_mask: CallbackMask::CB_UPDATE,
        update: Some(mover_update),
        ..bare_record(name)
    }
}

fn manifest(records: &[ScriptRecord]) -> ScriptManifest {
    ScriptManifest {
        abi_version: SCRIPT_ABI_VERSION,
        record_count: records.len(),
        records: records.as_ptr(),
    }
}

// ---- Round-trip ------------------------------------------------------------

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
    let ids: &'static ComponentIds = Box::leak(Box::new(ComponentIds::new()));
    let mut cx = ScriptCtx::new(Entity::new(1, 1), 0.016, 0.02, 0.0, world, ids);
    // SAFETY: `p` is aligned, Mover-sized storage; construct initializes it,
    // the update thunk mutates it, then drop tears it down exactly once.
    unsafe {
        (entry.construct())(p);
        (entry.callback(Callback::Update).unwrap())(p, &mut cx);
        (entry.callback(Callback::Update).unwrap())(p, &mut cx);
        let ticks = (*slot.as_ptr()).ticks;
        assert_eq!(ticks, 2, "update thunk must mutate the instance");
        (entry.deserialize())(p, std::ptr::null(), 0);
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
        std::ptr::drop_in_place(inst.cast::<Bulky>());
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
fn abi_version_mismatch_is_rejected() {
    let m = ScriptManifest {
        abi_version: SCRIPT_ABI_VERSION + 1,
        record_count: 0,
        records: std::ptr::null(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: empty manifest; not dereferenced.
    let err = unsafe { registry.register_manifest(&m, None) }.unwrap_err();
    assert_eq!(
        err,
        RegistryError::AbiVersionMismatch {
            expected: SCRIPT_ABI_VERSION,
            found: SCRIPT_ABI_VERSION + 1,
        }
    );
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
        abi_version: SCRIPT_ABI_VERSION,
        record_count: 1,
        records: std::ptr::null(),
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

// ---- Authored-field metadata (Wave S commit 10) ----------------------------

#[test]
fn field_metadata_and_defaults_round_trip_through_the_registry() {
    // A record advertising two authored fields plus a default-field payload,
    // exactly as the derive emits them. The registry must mirror both.
    static FIELDS: [FieldMeta; 2] = [
        FieldMeta {
            name_ptr: b"speed".as_ptr(),
            name_len: 5,
            kind: FieldKind::F32 as u32,
        },
        FieldMeta {
            name_ptr: b"target".as_ptr(),
            name_len: 6,
            kind: FieldKind::NodeRef as u32,
        },
    ];
    const DEFAULTS: &str = "speed = 2.5\ntarget = \"\"\n";

    let record = ScriptRecord {
        fields: FIELDS.as_ptr(),
        field_count: FIELDS.len(),
        default_fields_ptr: DEFAULTS.as_ptr(),
        default_fields_len: DEFAULTS.len(),
        ..bare_record("test_game::Mover")
    };
    let m = manifest(std::slice::from_ref(&record));
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: valid manifest for the call; FIELDS/DEFAULTS are 'static.
    unsafe { registry.register_manifest(&m, None) }.unwrap();

    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Mover"))
        .unwrap();
    let fields = entry.fields();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name, "speed");
    assert_eq!(fields[0].kind, FieldKind::F32);
    assert_eq!(fields[1].name, "target");
    assert_eq!(fields[1].kind, FieldKind::NodeRef);
    assert_eq!(entry.default_fields_toml(), DEFAULTS);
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
    assert_eq!(entry.default_fields_toml(), "");
}

#[test]
fn an_unknown_field_kind_is_rejected() {
    // A discriminant past the last known kind must be refused, not transmuted.
    static BAD_FIELDS: [FieldMeta; 1] = [FieldMeta {
        name_ptr: b"mystery".as_ptr(),
        name_len: 7,
        kind: 9999,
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

// ---- assign_component_type_id seam (commit-4 slot) -------------------------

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
