use super::*;
use crate::emitter::runtime::ParticleSystemComponent;

macro_rules! event_readback_helpers {
    ($system:ident, $vec:ty) => {
        impl $system {
            /// Take the death events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            pub(crate) fn take_death_events(&mut self) -> Vec<TestDeathEvent> {
                self.core_mut().death_events.drain(..).collect()
            }

            /// Take the collision events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            pub(crate) fn take_collision_events(&mut self) -> Vec<TestCollisionEvent> {
                self.core_mut().collision_events.drain(..).collect()
            }

            /// Particles born during the most recent step, in world space
            /// (empty unless the effect releases a sub-emitter on birth).
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            pub(crate) fn birth_points(&self) -> &[TriggerPoint<$vec>] {
                &self.core().births
            }
        }
    };
}

event_readback_helpers!(TestCpuSystem, acacia_core::Vector3);
