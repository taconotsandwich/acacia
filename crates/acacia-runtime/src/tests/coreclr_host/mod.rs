use super::*;

fn ownership() -> &'static CoreClrPlayOwnership {
    Box::leak(Box::new(std::sync::Mutex::new(CoreClrPlayOwnershipState::default())))
}

#[test]
fn managed_play_lease_rejects_a_second_session_until_release() {
    let ownership = ownership();
    let first = claim_coreclr_play_session_from(ownership).expect("first play session");
    let second = match claim_coreclr_play_session_from(ownership) {
        Ok(_) => panic!("second play session must be rejected"),
        Err(error) => error,
    };
    assert!(second.contains("already active"));

    drop(first);
    let replacement = claim_coreclr_play_session_from(ownership).expect("replacement play session");
    replacement.validate("reload managed play").unwrap();
}

#[test]
fn managed_play_lease_rejects_wrong_schedule_thread() {
    let ownership = ownership();
    let owner_thread = std::thread::current().id();
    let lease = claim_coreclr_play_session_from(ownership).expect("play session");
    let (spawned_thread, error) = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                (
                    std::thread::current().id(),
                    lease
                        .validate("reload managed play")
                        .expect_err("wrong schedule thread must be rejected"),
                )
            })
            .join()
            .expect("wrong-thread validation")
    });
    assert!(matches!(
        error,
        crate::ManagedPlayOwnerError::WrongThread {
            operation: "reload managed play",
            owner,
            current,
        } if owner == owner_thread && current == spawned_thread
    ));
    lease.validate("reload managed play").unwrap();

    let setup_error = std::thread::scope(|scope| {
        scope
            .spawn(|| match claim_coreclr_play_session_from(ownership) {
                Ok(_) => panic!("wrong-thread setup must be rejected"),
                Err(error) => error,
            })
            .join()
            .expect("wrong-thread setup validation")
    });
    assert!(setup_error.contains("cannot set up managed play"));
}

#[test]
fn managed_play_lease_rolls_back_when_setup_panics() {
    let ownership = ownership();
    let setup = std::panic::catch_unwind(|| {
        let _lease = claim_coreclr_play_session_from(ownership).expect("play session");
        panic!("setup failed");
    });
    assert!(setup.is_err());

    claim_coreclr_play_session_from(ownership).expect("retry after setup panic");
}

#[test]
fn managed_play_setup_cleanup_guard_delays_rollback_until_cleanup_finishes() {
    let ownership = ownership();
    let resource_lease = claim_coreclr_play_session_from(ownership).expect("play session");
    let setup_cleanup_guard = resource_lease.clone();
    drop(resource_lease);

    assert!(claim_coreclr_play_session_from(ownership).is_err());
    drop(setup_cleanup_guard);
    claim_coreclr_play_session_from(ownership).expect("retry after setup cleanup");
}
