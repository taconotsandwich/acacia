use super::*;

// ---------------------------------------------------------------------------
// W10 #7: Rust-side standalone session round-trip on the SUCCESS path.
//
// Complements the existing `standalone_tick_rejects_invalid_handle`
// (W10 M2 cookie-rejection test). Here we exercise the happy path:
//   1. `_create` returns a valid handle and installs the world ptr.
//   2. `_tick` succeeds repeatedly while the handle is alive.
//   3. `_destroy` clears the world ptr and frees the App.
//   4. After destroy, attempting to `_tick` the same registry ID is rejected.
//
// Creation installs an idle world without selecting a transport. Authenticated
// client or server startup is a separate explicit operation.
// ---------------------------------------------------------------------------

#[test]
fn acacia_net_standalone_create_tick_destroy_drives_idle_world() {
    use acacia_scripting_core::ffi::world_ptr::with_world;

    // Make sure no stale world ptr from another test in this binary
    // is lingering on this thread; `_create` would otherwise hit the
    // can_set guard and return Conflict.
    clear_world_ptr();
    acacia_clear_error();

    // 1) Create an idle standalone session.
    let mut handle: u64 = 0;
    let st = unsafe { ffi::acacia_net_standalone_create(&mut handle as *mut u64) };
    assert_eq!(
        st,
        StatusCode::Ok as u32,
        "standalone_create returned status {st} with error: {}",
        read_error()
    );
    assert!(handle != 0, "standalone_create produced a zero handle");

    // The world ptr must be installed during the standalone session
    // (this is what production C# callers rely on).
    let observed = with_world(|_| 42u32);
    assert_eq!(
        observed,
        Some(42),
        "standalone_create must install a thread-local world ptr"
    );

    // 2) Drive several ticks. `_tick` returns Ok and does not panic.
    for i in 0..3 {
        let st = unsafe { ffi::acacia_net_standalone_tick(handle) };
        assert_eq!(
            st,
            StatusCode::Ok as u32,
            "standalone_tick #{i} returned status {st}: {}",
            read_error()
        );
        // World ptr must still be installed across the tick.
        assert!(
            with_world(|_| ()).is_some(),
            "world ptr disappeared after standalone_tick #{i}"
        );
    }

    // 3) Destroy clears the world ptr and drops the App.
    let stale_handle = handle;
    let st = unsafe { ffi::acacia_net_standalone_destroy(&mut handle) };
    assert_eq!(
        st,
        StatusCode::Ok as u32,
        "standalone_destroy returned status {st}: {}",
        read_error()
    );
    assert_eq!(handle, 0, "standalone_destroy must consume its handle");
    assert!(
        with_world(|_| ()).is_none(),
        "world ptr should be cleared after standalone_destroy"
    );

    // 4) The stale registry ID no longer resolves and cannot touch the freed
    // App.
    let st = unsafe { ffi::acacia_net_standalone_tick(stale_handle) };
    assert_eq!(
        st,
        StatusCode::InvalidArgument as u32,
        "tick on destroyed handle must be InvalidArgument; got {st}"
    );

    // The "no leaks" criterion is implicit: if the destroy path had
    // failed to drop the App or clear the world ptr, the assertions
    // above would have caught it. Clear any error stamped by the
    // post-destroy tick so the next test in the binary sees a clean
    // slate.
    acacia_clear_error();
}

#[test]
fn standalone_handle_is_thread_affine_and_foreign_destroy_cannot_free_it() {
    clear_world_ptr();
    acacia_clear_error();
    let mut handle = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_create(&mut handle) },
        StatusCode::Ok as u32
    );

    let foreign = std::thread::spawn(move || {
        let mut foreign_handle = handle;
        let tick = unsafe { ffi::acacia_net_standalone_tick(foreign_handle) };
        let destroy = unsafe { ffi::acacia_net_standalone_destroy(&mut foreign_handle) };
        (tick, destroy, foreign_handle)
    })
    .join()
    .expect("foreign thread");
    assert_eq!(foreign.0, StatusCode::InvalidArgument as u32);
    assert_eq!(foreign.1, StatusCode::InvalidArgument as u32);
    assert_eq!(foreign.2, handle);

    assert_eq!(
        unsafe { ffi::acacia_net_standalone_tick(handle) },
        StatusCode::Ok as u32,
        "foreign destroy must leave the creator-owned session alive"
    );
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_destroy(&mut handle) },
        StatusCode::Ok as u32
    );
    assert_eq!(handle, 0);
    clear_world_ptr();
    acacia_clear_error();
}

#[test]
fn standalone_registry_ids_are_not_reused_after_destroy() {
    clear_world_ptr();
    let mut first = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_create(&mut first) },
        StatusCode::Ok as u32
    );
    let first_id = first;
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_destroy(&mut first) },
        StatusCode::Ok as u32
    );
    assert_eq!(first, 0);

    let mut second = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_create(&mut second) },
        StatusCode::Ok as u32
    );
    assert_ne!(first_id, second);
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_tick(first_id) },
        StatusCode::InvalidArgument as u32
    );
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_destroy(&mut second) },
        StatusCode::Ok as u32
    );
    assert_eq!(second, 0);
    clear_world_ptr();
    acacia_clear_error();
}
