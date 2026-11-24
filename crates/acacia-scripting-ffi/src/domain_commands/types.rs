#[cfg(feature = "acacia-animation3d")]
mod animation;
#[cfg(feature = "acacia-animation2d")]
mod animation2d;
#[cfg(feature = "acacia-rendering2d")]
mod render2d;
#[cfg(feature = "acacia-rendering3d")]
mod render3d;

#[cfg(feature = "acacia-animation3d")]
pub use animation::AnimationCommand;
#[cfg(feature = "acacia-animation2d")]
pub use animation2d::Animation2dCommand;
#[cfg(feature = "acacia-rendering2d")]
pub use render2d::Render2dCommand;
#[cfg(feature = "acacia-rendering3d")]
pub use render3d::Render3dCommand;

pub(super) fn register() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        crate::domain_commands::register_domain_command::<DomainCommand>(|world, command| {
            command.apply(world);
        });
        #[cfg(feature = "acacia-rendering3d")]
        render3d::register();
        #[cfg(feature = "acacia-rendering2d")]
        render2d::register();
        #[cfg(feature = "acacia-animation3d")]
        animation::register();
        #[cfg(feature = "acacia-animation2d")]
        animation2d::register();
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
