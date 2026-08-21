#[cfg(feature = "std")]
use alloc::{sync::Arc, vec::Vec};
#[cfg(feature = "std")]
use std::sync::Barrier;

use super::super::AppExit;

#[test]
fn app_exit_preserves_the_first_requested_code() {
    let exit = AppExit::default();
    assert!(!exit.is_requested());
    assert_eq!(exit.exit_code(), None);

    exit.request_with_code(-17);
    exit.request_with_code(23);
    exit.request();

    assert!(exit.is_requested());
    assert_eq!(exit.exit_code(), Some(-17));
    assert_eq!(exit.clone().exit_code(), Some(-17));
}

#[test]
#[cfg(feature = "std")]
fn concurrent_exit_requests_are_published_before_return() {
    const REQUESTS: i32 = 16;

    let exit = AppExit::default();
    let barrier = Arc::new(Barrier::new(REQUESTS as usize));
    let threads = (0..REQUESTS)
        .map(|exit_code| {
            let exit = exit.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                exit.request_with_code(exit_code);
                assert!(exit.exit_code().is_some());
            })
        })
        .collect::<Vec<_>>();

    for thread in threads {
        thread.join().unwrap();
    }

    assert!((0..REQUESTS).contains(&exit.exit_code().unwrap()));
}
