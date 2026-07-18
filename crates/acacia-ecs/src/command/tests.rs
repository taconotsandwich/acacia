use super::*;
use crate::component::{Health, Position, Velocity};
use crate::world::ComponentHook;
use crate::ChangeReader;
use acacia_core::{ArchetypeId, ComponentTypeId, RemovalPolicy};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(acacia_derive::Component)]
struct BundleMarker;

#[derive(acacia_derive::Component)]
struct RequiredValue(u32);

impl Default for RequiredValue {
    fn default() -> Self {
        Self(7)
    }
}

#[derive(acacia_derive::Component)]
struct RequiresValue;

#[derive(acacia_derive::Component)]
struct DropTracked {
    drops: Arc<AtomicUsize>,
    value: u32,
}

impl Drop for DropTracked {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

struct UnwindDropValue {
    drops: Arc<AtomicUsize>,
    value: u32,
    panic_on_drop: bool,
}

impl Drop for UnwindDropValue {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
        if self.panic_on_drop {
            panic!("forced component drop panic");
        }
    }
}

#[derive(acacia_derive::Component)]
struct UnwindDropA(UnwindDropValue);

#[derive(acacia_derive::Component)]
struct UnwindDropB(UnwindDropValue);

#[path = "tests/basic.rs"]
mod basic;
#[path = "tests/bundles.rs"]
mod bundles;
#[path = "tests/queue.rs"]
mod queue;
