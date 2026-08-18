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

/// Deferred command queue entry grouped by owning engine package.
#[derive(Debug)]
pub enum DomainCommand {
    #[cfg(feature = "acacia-rendering3d")]
    Render3d(Render3dCommand),
    #[cfg(feature = "acacia-rendering2d")]
    Render2d(Render2dCommand),
    #[cfg(feature = "acacia-animation3d")]
    Animation(AnimationCommand),
    #[cfg(feature = "acacia-animation2d")]
    Animation2d(Animation2dCommand),
}

#[cfg(feature = "acacia-rendering3d")]
impl From<Render3dCommand> for DomainCommand {
    fn from(command: Render3dCommand) -> Self {
        Self::Render3d(command)
    }
}

#[cfg(feature = "acacia-rendering2d")]
impl From<Render2dCommand> for DomainCommand {
    fn from(command: Render2dCommand) -> Self {
        Self::Render2d(command)
    }
}

#[cfg(feature = "acacia-animation3d")]
impl From<AnimationCommand> for DomainCommand {
    fn from(command: AnimationCommand) -> Self {
        Self::Animation(command)
    }
}

#[cfg(feature = "acacia-animation2d")]
impl From<Animation2dCommand> for DomainCommand {
    fn from(command: Animation2dCommand) -> Self {
        Self::Animation2d(command)
    }
}
