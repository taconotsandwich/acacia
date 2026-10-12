static FRESH_ID_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn fresh_ids_differ() {
    let _guard = FRESH_ID_TEST_LOCK
        .lock()
        .expect("fresh ID test lock poisoned");
    acacia_core::set_fresh_id_seed([0; 16]);

    assert_ne!(
        acacia_core::__private::fresh_uuid(),
        acacia_core::__private::fresh_uuid()
    );
}

#[test]
fn fresh_ids_are_pairwise_distinct() {
    let _guard = FRESH_ID_TEST_LOCK
        .lock()
        .expect("fresh ID test lock poisoned");
    acacia_core::set_fresh_id_seed([0; 16]);
    let mut ids: Vec<_> = (0..10_000)
        .map(|_| acacia_core::__private::fresh_uuid())
        .collect();
    ids.sort_unstable();

    assert!(ids.windows(2).all(|pair| pair[0] != pair[1]));
}

#[test]
#[cfg(not(feature = "std"))]
fn fresh_id_seed_replays_the_sequence() {
    let _guard = FRESH_ID_TEST_LOCK
        .lock()
        .expect("fresh ID test lock poisoned");
    let seed = [0x5A; 16];
    acacia_core::set_fresh_id_seed(seed);
    let first = acacia_core::__private::fresh_uuid();
    acacia_core::set_fresh_id_seed(seed);

    assert_eq!(acacia_core::__private::fresh_uuid(), first);
}

#[test]
#[cfg(not(feature = "std"))]
fn fresh_id_sequence_is_stable() {
    let _guard = FRESH_ID_TEST_LOCK
        .lock()
        .expect("fresh ID test lock poisoned");
    for (seed, expected) in [
        (
            [0; 16],
            [
                0xe220a8397b1d4daf_8000000000000000,
                0x910a2dec89024cc1_8000000000000001,
                0x975835de1c9746ce_8000000000000002,
            ],
        ),
        (
            [0x5A; 16],
            [
                0xb87af263214747f5_9a5a5a5a5a5a5a5a,
                0xcb5077b6d358469b_9a5a5a5a5a5a5a5b,
                0xcd026f8446cd4c94_9a5a5a5a5a5a5a58,
            ],
        ),
    ] {
        acacia_core::set_fresh_id_seed(seed);
        assert_eq!(
            expected.map(|_| acacia_core::__private::fresh_uuid().as_u128()),
            expected
        );
    }
}

#[test]
#[cfg(not(feature = "std"))]
fn concurrent_fresh_ids_cover_the_sequential_sequence() {
    let _guard = FRESH_ID_TEST_LOCK
        .lock()
        .expect("fresh ID test lock poisoned");
    let seed = [0x7B; 16];
    acacia_core::set_fresh_id_seed(seed);
    let mut expected: Vec<_> = (0..2048)
        .map(|_| acacia_core::__private::fresh_uuid())
        .collect();
    acacia_core::set_fresh_id_seed(seed);
    let mut actual = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    (0..256)
                        .map(|_| acacia_core::__private::fresh_uuid())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("fresh ID worker panicked"))
            .collect::<Vec<_>>()
    });
    expected.sort_unstable();
    actual.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn fresh_ids_have_v4_version_and_rfc4122_variant() {
    let _guard = FRESH_ID_TEST_LOCK
        .lock()
        .expect("fresh ID test lock poisoned");
    acacia_core::set_fresh_id_seed([0; 16]);
    let id = acacia_core::__private::fresh_uuid();

    assert_eq!(id.get_version(), Some(uuid::Version::Random));
    assert_eq!(id.get_variant(), uuid::Variant::RFC4122);
}
