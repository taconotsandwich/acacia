use alloc::sync::Arc;
use core::sync::atomic::{AtomicI32, AtomicU8, Ordering};

use acacia_ecs::Resource;

const APP_EXIT_OPEN: u8 = 0;
const APP_EXIT_RESERVED: u8 = 1;
const APP_EXIT_PUBLISHED: u8 = 2;

#[derive(Debug)]
struct AppExitState {
    phase: AtomicU8,
    exit_code: AtomicI32,
}

#[derive(Clone, Debug)]
pub struct AppExit {
    state: Arc<AppExitState>,
}

impl Default for AppExit {
    fn default() -> Self {
        Self {
            state: Arc::new(AppExitState {
                phase: AtomicU8::new(APP_EXIT_OPEN),
                exit_code: AtomicI32::new(0),
            }),
        }
    }
}

impl AppExit {
    pub fn request(&self) {
        self.request_with_code(0);
    }

    pub fn request_with_code(&self, exit_code: i32) {
        match self.state.phase.compare_exchange(
            APP_EXIT_OPEN,
            APP_EXIT_RESERVED,
            Ordering::Acquire,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                self.state.exit_code.store(exit_code, Ordering::Relaxed);
                self.state
                    .phase
                    .store(APP_EXIT_PUBLISHED, Ordering::Release);
            }
            Err(APP_EXIT_RESERVED) => {
                while self.state.phase.load(Ordering::Acquire) == APP_EXIT_RESERVED {
                    core::hint::spin_loop();
                }
            }
            Err(_) => {}
        }
    }

    pub fn is_requested(&self) -> bool {
        self.exit_code().is_some()
    }

    pub fn exit_code(&self) -> Option<i32> {
        (self.state.phase.load(Ordering::Acquire) == APP_EXIT_PUBLISHED)
            .then(|| self.state.exit_code.load(Ordering::Relaxed))
    }
}

impl Resource for AppExit {}
