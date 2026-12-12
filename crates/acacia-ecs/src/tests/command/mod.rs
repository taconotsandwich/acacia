use super::*;
use crate::ChangeReader;
use crate::component::{Health, Position, Velocity};
use crate::world::ComponentHook;
use acacia_core::{ArchetypeId, ComponentTypeId, RemovalPolicy};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct BundleMarker;

#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct RequiredValue(u32);

impl Default for RequiredValue {
    fn default() -> Self {
        Self(7)
    }
}

#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct RequiresValue;

#[derive(acacia_derive::Component)]
#[component(clone = never)]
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
#[component(clone = never)]
struct UnwindDropA(UnwindDropValue);

#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct UnwindDropB(UnwindDropValue);

mod basic;
mod bundles;
mod queue;
