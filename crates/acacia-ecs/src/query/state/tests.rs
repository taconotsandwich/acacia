use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::{ArchetypeId, Entity};

use super::QueryState;

use crate::archetype::ArchetypeTable;
use crate::change_detection::{ChangeRead, ChangeReader, CHANGE_CHUNK_ROWS};
use crate::component::{Health, Position, Tag, Velocity};
use crate::query::access::Access;
use crate::query::filter::{Added, Changed, QueryFilter, With, Without};
use crate::world::World;

static ARCHETYPE_CHECKS: AtomicUsize = AtomicUsize::new(0);
static CHANGED_ROW_CHECKS: AtomicUsize = AtomicUsize::new(0);
static ADDED_ROW_CHECKS: AtomicUsize = AtomicUsize::new(0);

struct CountingArchetypes;

unsafe impl QueryFilter for CountingArchetypes {
    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        ARCHETYPE_CHECKS.fetch_add(1, Ordering::SeqCst);
        true
    }
}

struct CountingChangedHealth;

unsafe impl QueryFilter for CountingChangedHealth {
    fn update_access(access: &mut Access) {
        <Changed<Health> as QueryFilter>::update_access(access);
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        <Changed<Health> as QueryFilter>::matches_archetype(table)
    }

    fn tracks_changes() -> bool {
        true
    }

    fn matches_chunk(table: &ArchetypeTable, chunk: usize, read: ChangeRead) -> bool {
        <Changed<Health> as QueryFilter>::matches_chunk(table, chunk, read)
    }

    fn matches_row(table: &ArchetypeTable, row: usize, read: ChangeRead) -> bool {
        CHANGED_ROW_CHECKS.fetch_add(1, Ordering::SeqCst);
        <Changed<Health> as QueryFilter>::matches_row(table, row, read)
    }
}

struct CountingAddedHealth;

unsafe impl QueryFilter for CountingAddedHealth {
    fn update_access(access: &mut Access) {
        <Added<Health> as QueryFilter>::update_access(access);
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        <Added<Health> as QueryFilter>::matches_archetype(table)
    }

    fn tracks_changes() -> bool {
        true
    }

    fn matches_chunk(table: &ArchetypeTable, chunk: usize, read: ChangeRead) -> bool {
        <Added<Health> as QueryFilter>::matches_chunk(table, chunk, read)
    }

    fn matches_row(table: &ArchetypeTable, row: usize, read: ChangeRead) -> bool {
        ADDED_ROW_CHECKS.fetch_add(1, Ordering::SeqCst);
        <Added<Health> as QueryFilter>::matches_row(table, row, read)
    }
}

#[path = "tests/caching.rs"]
mod caching;
#[path = "tests/changes.rs"]
mod changes;
#[path = "tests/queries.rs"]
mod queries;
