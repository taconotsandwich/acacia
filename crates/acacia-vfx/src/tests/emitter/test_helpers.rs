use super::*;

macro_rules! event_readback_helpers {
    ($system:ident, $vec:ty) => {
        impl $system {
            /// Take the death events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn take_death_events(&mut self) -> Vec<ParticleDeathEvent> {
                self.core_mut().death_events.drain(..).collect()
            }

            /// Take the collision events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn take_collision_events(&mut self) -> Vec<ParticleCollisionEvent> {
                self.core_mut().collision_events.drain(..).collect()
            }

            /// Particles born during the most recent step, in world space
            /// (empty unless the effect releases a sub-emitter on birth).
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn birth_points(&self) -> &[TriggerPoint<$vec>] {
                &self.core().births
            }
        }
    };
}

#[cfg(feature = "particles2d")]
event_readback_helpers!(CpuParticleSystem2D, glam::Vec2);
#[cfg(feature = "particles3d")]
event_readback_helpers!(CpuParticleSystem3D, glam::Vec3);
