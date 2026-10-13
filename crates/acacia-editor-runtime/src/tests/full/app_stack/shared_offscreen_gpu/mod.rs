use std::sync::{Mutex, OnceLock};

static DEVICE: OnceLock<Mutex<Option<acacia_gpu::GpuDevice>>> = OnceLock::new();

pub(super) fn get() -> Option<acacia_gpu::GpuDevice> {
    let cell = DEVICE.get_or_init(|| {
        let device = super::open_offscreen_gpu();
        if device.is_some() {
            acacia_gpu::test_helpers::register_exit_teardown(release);
        }
        Mutex::new(device)
    });
    // A panicking test leaves the master intact, so read through poison.
    cell.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn release() {
    let Some(cell) = DEVICE.get() else {
        return;
    };
    let taken = cell
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    drop(taken);
}
