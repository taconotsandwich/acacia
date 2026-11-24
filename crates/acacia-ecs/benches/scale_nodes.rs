use std::time::{Duration, Instant};

use acacia_ecs::{Access, LogicalAccessKey, System, World, WorldAccess};

const SCALE_DOMAIN: u64 = 0x5ca1e;

/// A system whose access and busy time a benchmark chooses directly, for
/// schedule shapes that would otherwise need one type per conflict key.
pub(crate) struct ScaleNode {
    access: Access,
    busy: Duration,
}

impl ScaleNode {
    /// Reads every key in `reads`, writes every key in `writes`, and spins for
    /// `busy` when run.
    pub(crate) fn new(reads: &[u64], writes: &[u64], busy: Duration) -> Box<Self> {
        let mut access = Access::new();
        for &key in reads {
            access.add_logical_read(LogicalAccessKey::new(SCALE_DOMAIN, key));
        }
        for &key in writes {
            access.add_logical_write(LogicalAccessKey::new(SCALE_DOMAIN, key));
        }
        Box::new(Self { access, busy })
    }
}

impl System for ScaleNode {
    fn name(&self) -> &str {
        "scale-node"
    }

    fn access(&self) -> &Access {
        &self.access
    }

    fn run_shared(&mut self, _world: WorldAccess<'_>) {
        if self.busy.is_zero() {
            return;
        }
        let start = Instant::now();
        while start.elapsed() < self.busy {
            std::hint::spin_loop();
        }
    }

    fn initialize(&mut self, _world: &mut World) {}
}
