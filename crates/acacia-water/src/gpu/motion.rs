use std::collections::{HashMap, HashSet};

use acacia_core::Entity;

/// Participation in this output, independent of the shared physical wave step.
#[derive(Default)]
pub(super) struct WaterMotionState {
    frame: Option<(u64, u64)>,
    previous: HashMap<Entity, u64>,
    ready: HashSet<Entity>,
}

impl WaterMotionState {
    pub(super) fn prepare(
        &mut self,
        physical_frame: u64,
        view_frame: u64,
        history_valid: bool,
        surfaces: impl Iterator<Item = (Entity, u64)>,
    ) {
        if self.frame == Some((physical_frame, view_frame)) && history_valid {
            return;
        }
        let continuous = history_valid
            && self.frame.is_some_and(|(physical, view)| {
                physical.checked_add(1) == Some(physical_frame)
                    && view.checked_add(1) == Some(view_frame)
            });
        self.ready.clear();
        let surfaces: HashMap<_, _> = surfaces.collect();
        if continuous {
            self.ready
                .extend(surfaces.iter().filter_map(|(&entity, generation)| {
                    (self.previous.get(&entity) == Some(generation)).then_some(entity)
                }));
        }
        self.previous = surfaces;
        self.frame = Some((physical_frame, view_frame));
    }

    pub(super) fn contains(&self, entity: Entity) -> bool {
        self.ready.contains(&entity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_output_requires_contiguous_participation_and_the_same_wave_field() {
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let mut first = WaterMotionState::default();
        let mut other = WaterMotionState::default();
        let field = |generation| std::iter::once((entity, generation));
        first.prepare(10, 0, false, field(10));
        assert!(!first.contains(entity));
        first.prepare(11, 1, true, field(10));
        assert!(first.contains(entity));
        first.prepare(11, 1, true, field(10));
        assert!(
            first.contains(entity),
            "a repeated reader must not consume history"
        );
        other.prepare(11, 0, false, field(10));
        assert!(
            !other.contains(entity),
            "another output cannot inherit validity"
        );
        first.prepare(12, 2, true, field(12));
        assert!(
            !first.contains(entity),
            "a rebuilt wave field starts at its current pose"
        );
        first.prepare(13, 3, true, field(12));
        assert!(first.contains(entity));
        first.prepare(15, 5, true, field(12));
        assert!(
            !first.contains(entity),
            "a feature participation gap cannot reuse old deformation"
        );
        first.prepare(16, 0, false, field(12));
        assert!(
            !first.contains(entity),
            "shape resets override retained typed state"
        );
    }
}
