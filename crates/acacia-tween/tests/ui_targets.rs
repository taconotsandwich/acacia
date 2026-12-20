#![cfg(all(feature = "ui", feature = "test-fixtures"))]
#[path = "ui_targets/css_motion/mod.rs"]
mod css_motion;
#[path = "ui_targets/scroll_motion.rs"]
mod scroll_motion;

use acacia_benchmark_support::ThreadCountingAllocator;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;
