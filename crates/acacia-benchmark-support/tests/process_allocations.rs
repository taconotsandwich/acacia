//! `ProcessCountingAllocator` counts for the whole process, so its test is the
//! only one of this binary.

use std::alloc::{Layout, alloc_zeroed};
use std::hint::black_box;
use std::thread;

use acacia_benchmark_support::counting_alloc::{Heap, ProcessCountingAllocator};

#[global_allocator]
static ALLOCATOR: ProcessCountingAllocator = ProcessCountingAllocator;

/// The test harness and a thread that starts allocate a few small blocks of
/// their own. Beside this many they round to none.
const BLOCKS: usize = 1000;
const SIZE: usize = 4096;
/// More than any system grants.
const TOO_LARGE: usize = isize::MAX as usize - SIZE;

/// What a step did to each of the blocks, with its bytes in units of `SIZE`.
#[derive(Debug, PartialEq, Eq)]
struct Change {
    allocated: i64,
    allocated_sizes: i64,
    held: i64,
    held_sizes: i64,
}

fn change<T>(step: impl FnOnce() -> T) -> (T, Change) {
    let before = Heap::now();
    let result = step();
    let after = Heap::now();
    let each = |before: u64, after: u64| ((after as f64 - before as f64) / BLOCKS as f64).round() as i64;
    let sizes = |before: u64, after: u64| ((after as f64 - before as f64) / (BLOCKS * SIZE) as f64).round() as i64;
    let change = Change {
        allocated: each(before.allocations, after.allocations),
        allocated_sizes: sizes(before.allocated_bytes, after.allocated_bytes),
        held: each(before.held(), after.held()),
        held_sizes: sizes(before.held_bytes(), after.held_bytes()),
    };
    (result, change)
}

#[test]
fn the_heap_counts_every_block_of_the_process_until_it_is_freed() {
    let one_each = Change {
        allocated: 1,
        allocated_sizes: 1,
        held: 1,
        held_sizes: 1,
    };
    let (mut blocks, allocated) = change(|| {
        (0..BLOCKS)
            .map(|_| black_box(Vec::<u8>::with_capacity(SIZE)))
            .collect::<Vec<_>>()
    });
    assert_eq!(allocated, one_each);
    let (zeroed, allocated) = change(|| (0..BLOCKS).map(|_| black_box(vec![0_u8; SIZE])).collect::<Vec<_>>());
    assert_eq!(allocated, one_each);

    let ((), resized) = change(|| {
        for block in &mut blocks {
            block.reserve_exact(2 * SIZE);
            black_box(block);
        }
    });
    assert_eq!(
        resized,
        Change {
            allocated: 1,
            allocated_sizes: 2,
            held: 0,
            held_sizes: 1,
        },
        "a resized block is a new block and a freed one"
    );

    let ((), refused) = change(|| {
        assert!(black_box(Vec::<u8>::new()).try_reserve_exact(TOO_LARGE).is_err());
        assert!(blocks[0].try_reserve_exact(TOO_LARGE).is_err());
        let layout = Layout::from_size_align(TOO_LARGE, 1).expect("a valid layout");
        // SAFETY: the layout's size is not zero.
        assert!(black_box(unsafe { alloc_zeroed(layout) }).is_null());
    });
    assert_eq!(
        refused,
        Change {
            allocated: 0,
            allocated_sizes: 0,
            held: 0,
            held_sizes: 0,
        },
        "a refused request is not counted"
    );

    let ((), freed) = change(|| drop(zeroed));
    assert_eq!(
        freed,
        Change {
            allocated: 0,
            allocated_sizes: 0,
            held: -1,
            held_sizes: -1,
        }
    );
    let (joined, freed) = change(|| thread::spawn(move || drop(blocks)).join());
    joined.expect("the other thread frees the blocks");
    assert_eq!(
        freed,
        Change {
            allocated: 0,
            allocated_sizes: 0,
            held: -1,
            held_sizes: -2,
        },
        "a block counts as freed on whichever thread frees it"
    );
}
