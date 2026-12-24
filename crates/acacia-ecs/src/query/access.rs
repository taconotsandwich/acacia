use acacia_core::__private::collections::HashSet;
use core::any::TypeId;

use acacia_core::ComponentTypeId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LogicalAccessKey {
    domain: u64,
    value: u64,
}

impl LogicalAccessKey {
    pub const fn new(domain: u64, value: u64) -> Self {
        Self { domain, value }
    }

    pub const fn domain(self) -> u64 {
        self.domain
    }

    pub const fn value(self) -> u64 {
        self.value
    }
}

/// Tracks which components and resources a system or query reads/writes.
/// Used for conflict detection in the scheduler.
#[derive(Debug, Clone, Default)]
pub struct Access {
    component_reads: HashSet<ComponentTypeId>,
    component_writes: HashSet<ComponentTypeId>,
    resource_reads: HashSet<TypeId>,
    resource_writes: HashSet<TypeId>,
    event_reads: HashSet<TypeId>,
    event_writes: HashSet<TypeId>,
    logical_reads: HashSet<LogicalAccessKey>,
    logical_writes: HashSet<LogicalAccessKey>,
    entity_allocator_read: bool,
    entity_allocator_write: bool,
    world_structural_allocation_read: bool,
    world_structural_allocation_write: bool,
}

impl Access {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_component_read(&mut self, id: ComponentTypeId) {
        assert!(
            !self.component_writes.contains(&id),
            "component access conflict: attempted to read component {:?} after declaring a write",
            id,
        );
        self.component_reads.insert(id);
    }

    pub fn add_component_write(&mut self, id: ComponentTypeId) {
        assert!(
            !self.component_writes.contains(&id),
            "component access conflict: attempted to write component {:?} more than once",
            id,
        );
        assert!(
            !self.component_reads.contains(&id),
            "component access conflict: attempted to write component {:?} after declaring a read",
            id,
        );
        self.component_writes.insert(id);
    }

    pub fn add_resource_read(&mut self, id: TypeId) {
        assert!(
            !self.resource_writes.contains(&id),
            "resource access conflict: attempted to read resource {:?} after declaring a write",
            id,
        );
        self.resource_reads.insert(id);
    }

    pub fn add_resource_write(&mut self, id: TypeId) {
        assert!(
            !self.resource_writes.contains(&id),
            "resource access conflict: attempted to write resource {:?} more than once",
            id,
        );
        assert!(
            !self.resource_reads.contains(&id),
            "resource access conflict: attempted to write resource {:?} after declaring a read",
            id,
        );
        self.resource_writes.insert(id);
    }

    pub fn add_event_read(&mut self, id: TypeId) {
        self.event_reads.insert(id);
    }

    pub fn add_event_write(&mut self, id: TypeId) {
        self.event_writes.insert(id);
    }

    pub fn add_logical_read(&mut self, key: LogicalAccessKey) {
        assert!(
            !self.logical_writes.contains(&key),
            "logical access conflict: attempted to read {:?} after declaring a write",
            key,
        );
        self.logical_reads.insert(key);
    }

    pub fn add_logical_write(&mut self, key: LogicalAccessKey) {
        assert!(
            !self.logical_writes.contains(&key),
            "logical access conflict: attempted to write {:?} more than once",
            key,
        );
        assert!(
            !self.logical_reads.contains(&key),
            "logical access conflict: attempted to write {:?} after declaring a read",
            key,
        );
        self.logical_writes.insert(key);
    }

    pub fn add_entity_allocator_read(&mut self) {
        self.entity_allocator_read = true;
    }

    pub fn add_entity_allocator_write(&mut self) {
        self.entity_allocator_write = true;
    }

    pub fn add_world_structural_allocation_read(&mut self) {
        self.world_structural_allocation_read = true;
    }

    pub fn add_world_structural_allocation_write(&mut self) {
        self.world_structural_allocation_write = true;
    }

    pub fn event_reads(&self) -> &HashSet<TypeId> {
        &self.event_reads
    }

    pub fn event_writes(&self) -> &HashSet<TypeId> {
        &self.event_writes
    }

    pub fn logical_reads(&self) -> &HashSet<LogicalAccessKey> {
        &self.logical_reads
    }

    pub fn logical_writes(&self) -> &HashSet<LogicalAccessKey> {
        &self.logical_writes
    }

    /// Check if this access conflicts with another.
    /// Conflicts occur when:
    /// - Both write to the same component
    /// - One writes and the other reads the same component
    /// - Both write to the same resource
    /// - One writes and the other reads the same resource
    pub fn conflicts_with(&self, other: &Access) -> bool {
        if self
            .component_writes
            .iter()
            .any(|id| other.component_writes.contains(id))
        {
            return true;
        }
        if self
            .component_writes
            .iter()
            .any(|id| other.component_reads.contains(id))
        {
            return true;
        }
        if self
            .component_reads
            .iter()
            .any(|id| other.component_writes.contains(id))
        {
            return true;
        }
        if self.resource_writes.iter().any(|id| other.resource_writes.contains(id)) {
            return true;
        }
        if self.resource_writes.iter().any(|id| other.resource_reads.contains(id)) {
            return true;
        }
        if self.resource_reads.iter().any(|id| other.resource_writes.contains(id)) {
            return true;
        }
        if self.event_writes.iter().any(|id| other.event_writes.contains(id)) {
            return true;
        }
        if self.event_writes.iter().any(|id| other.event_reads.contains(id)) {
            return true;
        }
        if self.event_reads.iter().any(|id| other.event_writes.contains(id)) {
            return true;
        }
        if self
            .logical_writes
            .iter()
            .any(|key| other.logical_writes.contains(key) || other.logical_reads.contains(key))
        {
            return true;
        }
        if self.logical_reads.iter().any(|key| other.logical_writes.contains(key)) {
            return true;
        }
        if self.entity_allocator_write && other.entity_allocator_write {
            return true;
        }
        if self.entity_allocator_write && other.entity_allocator_read {
            return true;
        }
        if self.entity_allocator_read && other.entity_allocator_write {
            return true;
        }
        if self.world_structural_allocation_write && other.world_structural_allocation_write {
            return true;
        }
        if self.world_structural_allocation_write && other.world_structural_allocation_read {
            return true;
        }
        if self.world_structural_allocation_read && other.world_structural_allocation_write {
            return true;
        }
        false
    }

    /// Whether nothing is written, entities and tables among it.
    pub(crate) fn only_reads(&self) -> bool {
        self.component_writes.is_empty()
            && self.resource_writes.is_empty()
            && self.event_writes.is_empty()
            && self.logical_writes.is_empty()
            && !self.entity_allocator_write
            && !self.world_structural_allocation_write
    }

    /// Merge another `Access` into this one, combining all reads and writes.
    pub fn merge(&mut self, other: &Access) {
        self.component_reads.extend(&other.component_reads);
        self.component_writes.extend(&other.component_writes);
        self.resource_reads.extend(&other.resource_reads);
        self.resource_writes.extend(&other.resource_writes);
        self.event_reads.extend(&other.event_reads);
        self.event_writes.extend(&other.event_writes);
        self.logical_reads.extend(&other.logical_reads);
        self.logical_writes.extend(&other.logical_writes);
        self.entity_allocator_read |= other.entity_allocator_read;
        self.entity_allocator_write |= other.entity_allocator_write;
        self.world_structural_allocation_read |= other.world_structural_allocation_read;
        self.world_structural_allocation_write |= other.world_structural_allocation_write;
    }

    pub fn component_reads(&self) -> &HashSet<ComponentTypeId> {
        &self.component_reads
    }

    pub fn component_writes(&self) -> &HashSet<ComponentTypeId> {
        &self.component_writes
    }

    pub fn resource_reads(&self) -> &HashSet<TypeId> {
        &self.resource_reads
    }

    pub fn resource_writes(&self) -> &HashSet<TypeId> {
        &self.resource_writes
    }

    pub fn reads_entity_allocator(&self) -> bool {
        self.entity_allocator_read
    }

    pub fn writes_entity_allocator(&self) -> bool {
        self.entity_allocator_write
    }

    pub fn reads_world_structural_allocation(&self) -> bool {
        self.world_structural_allocation_read
    }

    pub fn writes_world_structural_allocation(&self) -> bool {
        self.world_structural_allocation_write
    }
}

#[cfg(test)]
#[path = "../tests/query/access/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/query/access/proptest_tests/mod.rs"]
mod proptest_tests;
