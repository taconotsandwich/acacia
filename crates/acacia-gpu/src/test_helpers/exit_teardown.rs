use std::sync::Mutex;

static EXIT_TEARDOWNS: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

thread_local! {
    static GPU_TEST_THREAD: GpuTestThread = const { GpuTestThread };
}

struct GpuTestThread;

impl Drop for GpuTestThread {
    fn drop(&mut self) {
        // Device use can lazily register backend exit handlers after the probe.
        // Re-arm after each test thread finishes so cached devices are released
        // before those handlers, including when the thread only used a cache hit.
        register_exit_callback();
    }
}

unsafe extern "C" {
    fn atexit(callback: extern "C" fn()) -> std::os::raw::c_int;
}

pub fn track_gpu_test_thread() {
    GPU_TEST_THREAD.with(|_| {});
}

pub fn register_exit_teardown(teardown: fn()) {
    EXIT_TEARDOWNS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(teardown);
    track_gpu_test_thread();
    register_exit_callback();
}

fn register_exit_callback() {
    // SAFETY: the callback remains valid until process exit and synchronizes
    // access to the registry. Earlier callbacks find the registry already empty.
    assert_eq!(unsafe { atexit(run_exit_teardowns) }, 0);
}

extern "C" fn run_exit_teardowns() {
    // Exit teardown must continue even when a test panic poisoned the registry mutex.
    let teardowns: Vec<_> = EXIT_TEARDOWNS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .drain(..)
        .collect();
    for teardown in teardowns {
        let _ = std::panic::catch_unwind(teardown);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/test_helpers/teardown.rs"]
mod tests;
