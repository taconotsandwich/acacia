use super::DomainCommand;

static APPLIERS: crate::package_hooks::TypedRegistry = crate::package_hooks::TypedRegistry::new();

pub(super) fn register<T: Send + Sync + 'static>(apply: fn(&mut acacia_ecs::World, T)) {
    APPLIERS.register(apply);
}

pub(super) fn erase<T: Send + Sync + 'static>(command: T) -> DomainCommand {
    let apply = APPLIERS
        .get::<fn(&mut acacia_ecs::World, T)>()
        .expect("domain command type must be registered before it is queued");
    DomainCommand::new(move |world| apply(world, command))
}

pub(super) fn apply_domain_command(world: &mut acacia_ecs::World, cmd: DomainCommand) {
    cmd.apply(world);
}
