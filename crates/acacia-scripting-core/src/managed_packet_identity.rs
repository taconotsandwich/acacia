use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_DISPATCH_SERIAL: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_managed_request_id() -> u64 {
    next_nonzero(&NEXT_REQUEST_ID, "managed request id exhausted")
}

pub(crate) fn next_managed_dispatch_serial() -> u64 {
    next_nonzero(&NEXT_DISPATCH_SERIAL, "managed dispatch serial exhausted")
}

fn next_nonzero(counter: &AtomicU64, exhausted: &str) -> u64 {
    loop {
        let value = counter.fetch_add(1, Ordering::Relaxed);
        assert_ne!(value, u64::MAX, "{exhausted}");
        if value != 0 {
            return value;
        }
    }
}
