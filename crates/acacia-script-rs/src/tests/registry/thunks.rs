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
        core::ptr::drop_in_place(inst.cast::<DropSpy>());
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
        core::ptr::drop_in_place(inst.cast::<Heapy>());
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
