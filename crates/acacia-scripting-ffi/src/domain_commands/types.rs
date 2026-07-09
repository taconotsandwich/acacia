#[cfg(feature = "acacia-animation")]
mod animation;
#[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
mod animation2d;
#[cfg(feature = "internal-physics")]
mod joints;
#[cfg(feature = "acacia-physics2d")]
mod physics2d;
#[cfg(feature = "acacia-physics3d")]
mod physics3d;
#[cfg(feature = "acacia-render2d")]
mod render2d;
#[cfg(feature = "acacia-render3d")]
mod render3d;

#[cfg(feature = "acacia-animation")]
pub use animation::AnimationCommand;
#[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
pub use animation2d::Animation2dCommand;
#[cfg(feature = "internal-physics")]
pub use joints::JointCommand;
#[cfg(feature = "acacia-physics2d")]
pub use physics2d::Physics2dCommand;
#[cfg(feature = "acacia-physics3d")]
pub use physics3d::Physics3dCommand;
#[cfg(feature = "acacia-render2d")]
pub use render2d::Render2dCommand;
#[cfg(feature = "acacia-render3d")]
pub use render3d::Render3dCommand;

/// Deferred command queue entry grouped by owning engine package.
#[derive(Debug)]
pub enum DomainCommand {
    #[cfg(feature = "acacia-render3d")]
    Render3d(Render3dCommand),
    #[cfg(feature = "acacia-render2d")]
    Render2d(Render2dCommand),
    #[cfg(feature = "internal-physics")]
    Joint(JointCommand),
    #[cfg(feature = "acacia-physics3d")]
    Physics3d(Physics3dCommand),
    #[cfg(feature = "acacia-physics2d")]
    Physics2d(Physics2dCommand),
    #[cfg(feature = "acacia-animation")]
    Animation(AnimationCommand),
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
    Animation2d(Animation2dCommand),
}

#[cfg(feature = "acacia-render3d")]
impl From<Render3dCommand> for DomainCommand {
    fn from(command: Render3dCommand) -> Self {
        Self::Render3d(command)
    }
}

#[cfg(feature = "acacia-render2d")]
impl From<Render2dCommand> for DomainCommand {
    fn from(command: Render2dCommand) -> Self {
        Self::Render2d(command)
    }
}

#[cfg(feature = "internal-physics")]
impl From<JointCommand> for DomainCommand {
    fn from(command: JointCommand) -> Self {
        Self::Joint(command)
    }
}

#[cfg(feature = "acacia-physics3d")]
impl From<Physics3dCommand> for DomainCommand {
    fn from(command: Physics3dCommand) -> Self {
        Self::Physics3d(command)
    }
}

#[cfg(feature = "acacia-physics2d")]
impl From<Physics2dCommand> for DomainCommand {
    fn from(command: Physics2dCommand) -> Self {
        Self::Physics2d(command)
    }
}

#[cfg(feature = "acacia-animation")]
impl From<AnimationCommand> for DomainCommand {
    fn from(command: AnimationCommand) -> Self {
        Self::Animation(command)
    }
}

#[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
impl From<Animation2dCommand> for DomainCommand {
    fn from(command: Animation2dCommand) -> Self {
        Self::Animation2d(command)
    }
}
