use std::sync::{Mutex, MutexGuard};

static MANAGED_PLAY_TEST_SERIAL: Mutex<()> = Mutex::new(());

pub(crate) struct ManagedPlayTestGuard {
    _serial: MutexGuard<'static, ()>,
}

impl Drop for ManagedPlayTestGuard {
    fn drop(&mut self) {
        super::play::reset_managed_play_for_tests();
    }
}

pub(crate) fn enter_managed_play_test() -> ManagedPlayTestGuard {
    let serial = MANAGED_PLAY_TEST_SERIAL
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    super::play::reset_managed_play_for_tests();
    ManagedPlayTestGuard { _serial: serial }
}
