use alloc::boxed::Box;

use crate::system::function_system::{IntoSystem, System};

/// A typed label for a group of systems within a phase.
///
/// Implementors provide a static string label that maps to the existing
/// string-based set machinery in `PhaseExecutor`.
///
/// # Example
///
/// ```ignore
/// struct Physics;
/// impl SystemSet for Physics {
///     fn label() -> &'static str { "Physics" }
/// }
/// ```
pub trait SystemSet: 'static {
    fn label() -> &'static str;
}

/// Configuration wrapper produced by `.in_set::<S>()`.
///
/// Holds a boxed system and the set label it should be registered in.
pub struct SystemConfig {
    pub(crate) system: Box<dyn System>,
    pub(crate) set_label: &'static str,
}

/// Extension trait that adds `.in_set::<S>()` to anything implementing `IntoSystem`.
pub trait IntoSystemConfig<Params> {
    fn in_set<S: SystemSet>(self) -> SystemConfig;
}

impl<Params, T> IntoSystemConfig<Params> for T
where
    T: IntoSystem<Params, System: 'static>,
{
    fn in_set<S: SystemSet>(self) -> SystemConfig {
        SystemConfig {
            system: Box::new(self.into_system()),
            set_label: S::label(),
        }
    }
}
