use std::{cell::Cell, time::Duration};

thread_local! {
    static CURRENT: Cell<Option<Duration>> = const { Cell::new(None) };
}

struct Reset;

impl Drop for Reset {
    fn drop(&mut self) {
        CURRENT.with(|clock| clock.set(None));
    }
}

/// Run on this thread with a clock advanced explicitly by the workload.
pub fn with_clock<T>(run: impl FnOnce() -> T) -> T {
    CURRENT.with(|clock| {
        assert!(
            clock.get().is_none(),
            "a controlled clock is already active"
        );
        clock.set(Some(Duration::ZERO));
    });
    let _reset = Reset;
    run()
}

/// Advance the active clock without sleeping or reading host time.
pub fn advance(elapsed: Duration) {
    CURRENT.with(|clock| {
        let now = clock.get().expect("a controlled clock must be active");
        clock.set(Some(
            now.checked_add(elapsed).expect("controlled clock overflow"),
        ));
    });
}

pub(super) fn now() -> Option<Duration> {
    CURRENT.with(Cell::get)
}
