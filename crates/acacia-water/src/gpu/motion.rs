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
#[path = "../tests/gpu/motion/mod.rs"]
mod tests;
