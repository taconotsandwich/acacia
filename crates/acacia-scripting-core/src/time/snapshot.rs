use std::cell::Cell;

use super::TimeResource;

thread_local! {
    static SNAPSHOT: Cell<Option<TimeResource>> = const { Cell::new(None) };
}

pub fn with_script_time_snapshot<T>(time: TimeResource, operation: impl FnOnce() -> T) -> T {
    struct Restore(Option<TimeResource>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SNAPSHOT.with(|snapshot| snapshot.set(self.0));
        }
    }
    let _restore = Restore(SNAPSHOT.with(|snapshot| snapshot.replace(Some(time))));
    operation()
}

pub(crate) fn script_time_snapshot() -> Option<TimeResource> {
    SNAPSHOT.with(Cell::get)
}
