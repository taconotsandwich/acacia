pub(super) fn register() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        crate::domain_commands::register_domain_command::<DomainCommand>(|world, command| {
            command.apply(world);
        });
    });
}

type Apply = Box<dyn FnOnce(&mut acacia_ecs::World) + Send + Sync>;

pub struct DomainCommand {
    apply: Apply,
}

impl DomainCommand {
    pub(super) fn new(apply: impl FnOnce(&mut acacia_ecs::World) + Send + Sync + 'static) -> Self {
        Self {
            apply: Box::new(apply),
        }
    }

    pub(super) fn apply(self, world: &mut acacia_ecs::World) {
        (self.apply)(world);
    }
}

impl std::fmt::Debug for DomainCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DomainCommand")
            .finish_non_exhaustive()
    }
}
