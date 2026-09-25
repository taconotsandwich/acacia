use super::*;
use crate::change_detection::CHANGE_CHUNK_ROWS;
use crate::disable::ActivityChange;

/// Despawns kept for activity readers. Double-buffered like events: an entry
/// lives through the frame after the one that logged it.
#[derive(Default)]
pub(crate) struct DespawnLog {
    previous: Vec<(Entity, ChangeCursor)>,
    current: Vec<(Entity, ChangeCursor)>,
}

impl DespawnLog {
    pub(super) fn push(&mut self, entity: Entity, cursor: ChangeCursor) {
        self.current.push((entity, cursor));
    }

    pub(super) fn swap(&mut self) {
        core::mem::swap(&mut self.previous, &mut self.current);
        self.current.clear();
    }

    fn iter(&self, read: ChangeRead) -> impl Iterator<Item = Entity> + '_ {
        self.previous
            .iter()
            .chain(&self.current)
            .filter(move |(_, cursor)| read.contains(*cursor))
            .map(|(entity, _)| *entity)
    }
}

impl World {
    pub fn is_active_in_hierarchy(&self, entity: Entity) -> bool {
        match self.entity_location(entity) {
            None => false,
            Some((_, row)) if row == u32::MAX as usize => true,
            Some((archetype_id, row)) => self.archetypes.get(archetype_id).row_active(row),
        }
    }

    /// Yield every entity whose activity in the hierarchy changed inside
    /// `read`, then every entity despawned inside it. An entity toggled more
    /// than once reports its state at the end of the window.
    pub fn iter_activity_changes(
        &self,
        read: ChangeRead,
    ) -> impl Iterator<Item = ActivityChange> + '_ {
        let rows = self
            .archetypes
            .active_ids()
            .iter()
            .map(|id| self.archetypes.get(*id))
            .flat_map(move |table| {
                let activity = table.activity();
                (0..table.len().div_ceil(CHANGE_CHUNK_ROWS))
                    .filter(move |&chunk| {
                        activity.activated_chunk_may_match(chunk, read)
                            || activity.deactivated_chunk_may_match(chunk, read)
                    })
                    .flat_map(move |chunk| {
                        let start = chunk * CHANGE_CHUNK_ROWS;
                        start..(start + CHANGE_CHUNK_ROWS).min(table.len())
                    })
                    .filter(move |&row| {
                        let stamps = activity.activation(row);
                        read.contains(stamps.activated) || read.contains(stamps.deactivated)
                    })
                    .map(move |row| ActivityChange {
                        entity: table.entity_at(row),
                        active: table.row_active(row),
                        despawned: false,
                    })
            });
        let despawned = self.despawn_log.iter(read).map(|entity| ActivityChange {
            entity,
            active: false,
            despawned: true,
        });
        rows.chain(despawned)
    }

    pub(crate) fn is_disabled_by_parent(&self, entity: Entity) -> bool {
        match self.entity_location(entity) {
            Some((archetype_id, row)) if row != u32::MAX as usize => self
                .archetypes
                .get(archetype_id)
                .activity()
                .inherited_inactive(row),
            _ => false,
        }
    }

    pub(crate) fn set_disabled_by_parent(&mut self, entity: Entity, disabled: bool) {
        if self.is_disabled_by_parent(entity) == disabled {
            return;
        }
        // A reserved entity has no row to hold the bit until it is flushed.
        if self
            .entity_location(entity)
            .is_some_and(|(_, row)| row == u32::MAX as usize)
        {
            self.flush_reserved_entity(entity);
        }
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return;
        };
        let table = self.archetypes.get_mut(archetype_id);
        table.activity_mut().set_inherited_inactive(row, disabled);
        if !table.is_self_disabled() {
            self.stamp_activity(archetype_id, row, !disabled);
        }
    }

    /// Record that the row's effective activity just flipped to `active`.
    pub(super) fn stamp_activity(&mut self, archetype_id: ArchetypeId, row: usize, active: bool) {
        let cursor = self.next_change_cursor();
        let activity = self.archetypes.get_mut(archetype_id).activity_mut();
        if active {
            activity.stamp_activated(row, cursor);
        } else {
            activity.stamp_deactivated(row, cursor);
        }
    }
}
