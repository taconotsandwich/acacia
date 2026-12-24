use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::system::condition::{Condition, ConditionalSystem, IntoCondition};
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

/// A system with the set it belongs to and the conditions it runs under,
/// for [`Schedule::add_system_config`](super::Schedule::add_system_config).
pub struct SystemConfig {
    system: Box<dyn System>,
    conditions: Vec<Box<dyn Condition>>,
    pub(crate) set_label: &'static str,
}

impl SystemConfig {
    /// Put the system in the set `S`.
    pub fn in_set<S: SystemSet>(mut self) -> Self {
        self.set_label = S::label();
        self
    }

    /// Run the system only while `condition` holds, and every condition it
    /// was given before. See [`IntoSystemConfig::run_if`].
    pub fn run_if<ConditionParams>(mut self, condition: impl IntoCondition<ConditionParams>) -> Self {
        self.conditions.push(Box::new(condition.into_condition()));
        self
    }

    /// The system under its conditions, without its set, for a registration
    /// that names the set itself, as
    /// [`Schedule::upsert_boxed_system`](super::Schedule::upsert_boxed_system)
    /// does.
    pub fn into_boxed_system(self) -> Box<dyn System> {
        if self.conditions.is_empty() {
            self.system
        } else {
            Box::new(ConditionalSystem::new(self.conditions, self.system))
        }
    }
}

/// Configures anything that implements `IntoSystem`.
pub trait IntoSystemConfig<Params>: Sized {
    /// The system in no set and under no condition.
    fn into_config(self) -> SystemConfig;

    /// Put the system in the set `S`.
    fn in_set<S: SystemSet>(self) -> SystemConfig {
        self.into_config().in_set::<S>()
    }

    /// Run the system only when `condition` holds. It is asked each time the
    /// system would have run, and what it reads counts as read by the system.
    /// The system sees every change since its last run, however often it was
    /// skipped, but not the events that were only there meanwhile.
    fn run_if<ConditionParams>(self, condition: impl IntoCondition<ConditionParams>) -> SystemConfig {
        self.into_config().run_if(condition)
    }
}

impl<Params, T> IntoSystemConfig<Params> for T
where
    T: IntoSystem<Params, System: 'static>,
{
    fn into_config(self) -> SystemConfig {
        SystemConfig {
            system: Box::new(self.into_system()),
            conditions: Vec::new(),
            set_label: "",
        }
    }
}
