pub mod collections {
    #[cfg(not(feature = "std"))]
    pub use hashbrown::{hash_map, hash_set, HashMap, HashSet};
    #[cfg(feature = "std")]
    pub use std::collections::{hash_map, hash_set, HashMap, HashSet};
}

pub mod sync {
    #[cfg(feature = "std")]
    pub use parking_lot::{RawMutex, RawRwLock};
    #[cfg(not(feature = "std"))]
    pub type RawMutex = spin::Mutex<()>;
    #[cfg(not(feature = "std"))]
    pub type RawRwLock = spin::RwLock<()>;

    pub type Mutex<T> = lock_api::Mutex<RawMutex, T>;
    pub type MutexGuard<'a, T> = lock_api::MutexGuard<'a, RawMutex, T>;
    pub type MappedMutexGuard<'a, T> = lock_api::MappedMutexGuard<'a, RawMutex, T>;
    pub type RwLock<T> = lock_api::RwLock<RawRwLock, T>;
    pub type RwLockReadGuard<'a, T> = lock_api::RwLockReadGuard<'a, RawRwLock, T>;
    pub type RwLockWriteGuard<'a, T> = lock_api::RwLockWriteGuard<'a, RawRwLock, T>;
    pub type MappedRwLockReadGuard<'a, T> = lock_api::MappedRwLockReadGuard<'a, RawRwLock, T>;
    pub type MappedRwLockWriteGuard<'a, T> = lock_api::MappedRwLockWriteGuard<'a, RawRwLock, T>;

    #[cfg(feature = "std")]
    pub struct Once<T>(std::sync::OnceLock<T>);

    #[cfg(not(feature = "std"))]
    pub struct Once<T>(spin::Once<T>);

    #[cfg(feature = "std")]
    impl<T> Once<T> {
        pub const fn new() -> Self {
            Self(std::sync::OnceLock::new())
        }

        pub fn get(&self) -> Option<&T> {
            self.0.get()
        }

        pub fn get_or_init(&self, f: impl FnOnce() -> T) -> &T {
            self.0.get_or_init(f)
        }
    }

    #[cfg(not(feature = "std"))]
    impl<T> Once<T> {
        pub const fn new() -> Self {
            Self(spin::Once::new())
        }

        pub fn get(&self) -> Option<&T> {
            self.0.get()
        }

        pub fn get_or_init(&self, f: impl FnOnce() -> T) -> &T {
            self.0.call_once(f)
        }
    }

    impl<T> Default for Once<T> {
        fn default() -> Self {
            Self::new()
        }
    }
}

/// Panic-boundary helpers shared by engine crates.
///
/// With `std` disabled, panic catching is intentionally unavailable: bare
/// targets use aborting panics, so `catch_unwind` executes the closure directly.
pub mod panic {
    #[cfg(not(feature = "std"))]
    use alloc::boxed::Box;
    #[cfg(not(feature = "std"))]
    use core::any::Any;
    #[cfg(not(feature = "std"))]
    use core::ops::{Deref, DerefMut};

    #[cfg(feature = "std")]
    pub use core::panic::AssertUnwindSafe;
    #[cfg(feature = "std")]
    pub use std::panic::{catch_unwind, resume_unwind};
    #[cfg(feature = "std")]
    pub use std::thread::panicking;

    #[cfg(not(feature = "std"))]
    pub struct AssertUnwindSafe<T>(pub T);

    #[cfg(not(feature = "std"))]
    impl<T> Deref for AssertUnwindSafe<T> {
        type Target = T;

        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    #[cfg(not(feature = "std"))]
    impl<T> DerefMut for AssertUnwindSafe<T> {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.0
        }
    }

    #[cfg(not(feature = "std"))]
    pub fn catch_unwind<F: FnOnce() -> R, R>(
        f: AssertUnwindSafe<F>,
    ) -> Result<R, Box<dyn Any + Send>> {
        Ok((f.0)())
    }

    #[cfg(not(feature = "std"))]
    pub fn resume_unwind(_payload: Box<dyn Any + Send>) -> ! {
        panic!("resume_unwind called without std")
    }

    #[cfg(not(feature = "std"))]
    pub fn panicking() -> bool {
        false
    }
}

#[cfg(feature = "std")]
pub fn fresh_uuid() -> uuid::Uuid {
    uuid::Uuid::new_v4()
}

#[cfg(not(feature = "std"))]
use core::sync::atomic::{AtomicU64, Ordering};

#[cfg(not(feature = "std"))]
static SEED_HI: AtomicU64 = AtomicU64::new(0);
#[cfg(not(feature = "std"))]
static SEED_LO: AtomicU64 = AtomicU64::new(0);
#[cfg(not(feature = "std"))]
static COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(not(feature = "std"))]
fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

#[cfg(not(feature = "std"))]
pub fn fresh_uuid() -> uuid::Uuid {
    use uuid::{Builder, Variant, Version};

    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let hi = SEED_HI.load(Ordering::Relaxed) ^ splitmix64(n);
    let lo = SEED_LO.load(Ordering::Relaxed) ^ n;
    Builder::from_u128((u128::from(hi) << 64) | u128::from(lo))
        .with_version(Version::Random)
        .with_variant(Variant::RFC4122)
        .into_uuid()
}

/// Sets the deterministic source used for fresh IDs without `std`.
///
/// Builds with `std` seed fresh IDs from the operating system, so this call is
/// accepted and ignored.
///
/// Bare-metal hosts should call this once at boot with hardware entropy so IDs
/// differ between runs. The default seed is zero. Generated IDs are v4-shaped
/// but are not random.
pub fn set_fresh_id_seed(seed: [u8; 16]) {
    #[cfg(feature = "std")]
    let _ = seed;

    #[cfg(not(feature = "std"))]
    {
        let hi = u64::from_be_bytes(seed[..8].try_into().expect("seed half has fixed length"));
        let lo = u64::from_be_bytes(seed[8..].try_into().expect("seed half has fixed length"));
        SEED_HI.store(hi, Ordering::Relaxed);
        SEED_LO.store(lo, Ordering::Relaxed);
        COUNTER.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::sync::Once;

    #[test]
    fn once_initializes_once_and_returns_the_same_reference() {
        let once = Once::new();
        let first = once.get_or_init(|| 17);
        let second = once.get_or_init(|| 29);

        assert_eq!(*first, 17);
        assert!(core::ptr::eq(first, second));
        assert!(core::ptr::eq(
            first,
            once.get().expect("once is initialized")
        ));
    }

    #[cfg(not(feature = "std"))]
    static FRESH_ID_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(not(feature = "std"))]
    #[test]
    fn fresh_ids_differ() {
        let _guard = FRESH_ID_TEST_LOCK
            .lock()
            .expect("fresh ID test lock poisoned");
        super::set_fresh_id_seed([0; 16]);

        assert_ne!(super::fresh_uuid(), super::fresh_uuid());
    }

    #[cfg(not(feature = "std"))]
    #[test]
    fn fresh_ids_are_pairwise_distinct() {
        let _guard = FRESH_ID_TEST_LOCK
            .lock()
            .expect("fresh ID test lock poisoned");
        super::set_fresh_id_seed([0; 16]);
        let mut ids: alloc::vec::Vec<_> = (0..10_000).map(|_| super::fresh_uuid()).collect();
        ids.sort_unstable();

        assert!(ids.windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[cfg(not(feature = "std"))]
    #[test]
    fn fresh_id_seed_replays_the_sequence() {
        let _guard = FRESH_ID_TEST_LOCK
            .lock()
            .expect("fresh ID test lock poisoned");
        let seed = [0x5A; 16];
        super::set_fresh_id_seed(seed);
        let first = super::fresh_uuid();
        super::set_fresh_id_seed(seed);

        assert_eq!(super::fresh_uuid(), first);
    }

    #[cfg(not(feature = "std"))]
    #[test]
    fn fresh_ids_have_v4_version_and_rfc4122_variant() {
        let _guard = FRESH_ID_TEST_LOCK
            .lock()
            .expect("fresh ID test lock poisoned");
        super::set_fresh_id_seed([0; 16]);
        let id = super::fresh_uuid();

        assert_eq!(id.get_version(), Some(uuid::Version::Random));
        assert_eq!(id.get_variant(), uuid::Variant::RFC4122);
    }
}
