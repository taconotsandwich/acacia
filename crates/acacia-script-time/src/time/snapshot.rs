use std::cell::Cell;

use super::TimeSnapshot;

thread_local! {
    static SNAPSHOT: Cell<Option<TimeSnapshot>> = const { Cell::new(None) };
}

pub fn with_script_time_snapshot<T>(time: TimeSnapshot, operation: impl FnOnce() -> T) -> T {
    struct Restore(Option<TimeSnapshot>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SNAPSHOT.with(|snapshot| snapshot.set(self.0));
        }
    }
    let _restore = Restore(SNAPSHOT.with(|snapshot| snapshot.replace(Some(time))));
    operation()
}

pub fn script_time_snapshot() -> Option<TimeSnapshot> {
    SNAPSHOT.with(Cell::get)
}
