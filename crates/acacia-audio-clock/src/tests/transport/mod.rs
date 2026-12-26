use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};

#[derive(Default)]
struct Counter(AtomicUsize);

impl Counter {
    fn get(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Wake for Counter {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn a_suspended_producer_cannot_block_the_consumer() {
    let (sender, mut receiver) = runtime_channel(1);
    let wakes = Arc::new(Counter::default());
    sender.set_waker(Waker::from(Arc::clone(&wakes)));
    sender.try_send(25u64).unwrap();
    assert_eq!(wakes.get(), 1);
    let producer = sender.0.lock().unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(receiver.pop().unwrap(), 25);
        assert!(receiver.pop().is_err());
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(sender.try_send(50u64).is_err());
    drop(producer);
    sender.try_send(50u64).unwrap();
    assert_eq!(wakes.get(), 2);
}

#[test]
fn runtime_sender_coalesces_wakes_until_pop_and_wakes_when_set_with_waiting_items() {
    let (sender, mut receiver) = runtime_channel(4);
    sender.try_send(1u32).unwrap();
    sender.try_send(2u32).unwrap();

    let wakes = Arc::new(Counter::default());
    sender.set_waker(Waker::from(Arc::clone(&wakes)));
    assert_eq!(wakes.get(), 1, "items already waiting wake on set_waker");

    // Additional sends before any pop do not wake again.
    sender.try_send(3u32).unwrap();
    assert_eq!(wakes.get(), 1);

    assert_eq!(receiver.pop(), Ok(1));
    assert_eq!(receiver.pop(), Ok(2));
    assert_eq!(receiver.pop(), Ok(3));
    assert!(receiver.is_empty());

    // After draining, the next send wakes once more.
    sender.try_send(4u32).unwrap();
    assert_eq!(wakes.get(), 2);
    assert_eq!(receiver.pop(), Ok(4));
}

#[test]
fn mailbox_wakes_once_per_unread_publication_and_takes_without_allocating() {
    let mailbox = Mailbox::<u64>::default();
    mailbox.put(Box::new(10));

    let wakes = Arc::new(Counter::default());
    mailbox.set_waker(Waker::from(Arc::clone(&wakes)));
    assert_eq!(wakes.get(), 1, "value already waiting wakes on set_waker");

    // Replacing an unread value drops the old box here without a second wake.
    mailbox.put(Box::new(20));
    assert_eq!(wakes.get(), 1);

    let mut taken = None;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        taken = mailbox.take();
        assert!(mailbox.take().is_none());
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(taken.as_deref(), Some(&20));

    mailbox.put(Box::new(30));
    assert_eq!(wakes.get(), 2);
}
