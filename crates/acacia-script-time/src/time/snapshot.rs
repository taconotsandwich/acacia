use std::cell::Cell;

use super::TimeSnapshot;

thread_local! {
    static SNAPSHOT: Cell<Option<TimeSnapshot>> = const { Cell::new(None) };
}

/// Runs `operation` with `time` as this thread's snapshot, and gives back its
/// result and the snapshot as `operation` left it, changed by
/// [`set_script_time_snapshot`] or not.
pub fn with_script_time_snapshot<T>(time: TimeSnapshot, operation: impl FnOnce() -> T) -> (T, TimeSnapshot) {
    struct Restore(Option<TimeSnapshot>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SNAPSHOT.with(|snapshot| snapshot.set(self.0));
        }
    }
    let _restore = Restore(SNAPSHOT.with(|snapshot| snapshot.replace(Some(time))));
    let output = operation();
    (output, SNAPSHOT.with(Cell::get).unwrap_or(time))
}

pub fn script_time_snapshot() -> Option<TimeSnapshot> {
    SNAPSHOT.with(Cell::get)
}

/// Replaces the snapshot of the innermost [`with_script_time_snapshot`] on this
/// thread. Outside every scope it does nothing and returns `false`, so no
/// snapshot outlives the scope that set it.
pub fn set_script_time_snapshot(time: TimeSnapshot) -> bool {
    SNAPSHOT.with(|snapshot| {
        let active = snapshot.get().is_some();
        if active {
            snapshot.set(Some(time));
        }
        active
    })
}
