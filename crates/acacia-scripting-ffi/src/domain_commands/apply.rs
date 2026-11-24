use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use super::DomainCommand;

type Appliers = HashMap<TypeId, Box<dyn Any + Send + Sync>>;

fn appliers() -> &'static RwLock<Appliers> {
    static APPLIERS: OnceLock<RwLock<Appliers>> = OnceLock::new();
    APPLIERS.get_or_init(RwLock::default)
}

pub(super) fn register<T: Send + Sync + 'static>(apply: fn(&mut acacia_ecs::World, T)) {
    let mut appliers = appliers()
        .write()
        .expect("domain command registry poisoned");
    appliers
        .entry(TypeId::of::<T>())
        .or_insert_with(|| Box::new(apply));
}

pub(super) fn erase<T: Send + Sync + 'static>(command: T) -> DomainCommand {
    let appliers = appliers().read().expect("domain command registry poisoned");
    let apply = *appliers
        .get(&TypeId::of::<T>())
        .and_then(|apply| apply.downcast_ref::<fn(&mut acacia_ecs::World, T)>())
        .expect("domain command type must be registered before it is queued");
    DomainCommand::new(move |world| apply(world, command))
}

pub(super) fn apply_domain_command(world: &mut acacia_ecs::World, cmd: DomainCommand) {
    cmd.apply(world);
}
