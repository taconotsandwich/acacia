use std::any::TypeId;
use std::collections::HashSet;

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
        if self
            .resource_writes
            .iter()
            .any(|id| other.resource_writes.contains(id))
        {
            return true;
        }
        if self
            .resource_writes
            .iter()
            .any(|id| other.resource_reads.contains(id))
        {
            return true;
        }
        if self
            .resource_reads
            .iter()
            .any(|id| other.resource_writes.contains(id))
        {
            return true;
        }
        if self
            .event_writes
            .iter()
            .any(|id| other.event_writes.contains(id))
        {
            return true;
        }
        if self
            .event_writes
            .iter()
            .any(|id| other.event_reads.contains(id))
        {
            return true;
        }
        if self
            .event_reads
            .iter()
            .any(|id| other.event_writes.contains(id))
        {
            return true;
        }
        if self
            .logical_writes
            .iter()
            .any(|key| other.logical_writes.contains(key) || other.logical_reads.contains(key))
        {
            return true;
        }
        if self
            .logical_reads
            .iter()
            .any(|key| other.logical_writes.contains(key))
        {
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
mod tests {
    use super::*;

    fn comp_id(n: usize) -> ComponentTypeId {
        ComponentTypeId(n)
    }

    fn res_id<T: 'static>() -> TypeId {
        TypeId::of::<T>()
    }

    struct ResA;
    struct ResB;

    #[test]
    fn write_write_conflict_same_component() {
        let mut a = Access::new();
        a.add_component_write(comp_id(1));
        let mut b = Access::new();
        b.add_component_write(comp_id(1));
        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn write_read_conflict_same_component() {
        let mut a = Access::new();
        a.add_component_write(comp_id(1));
        let mut b = Access::new();
        b.add_component_read(comp_id(1));
        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn read_write_conflict_same_component() {
        let mut a = Access::new();
        a.add_component_read(comp_id(1));
        let mut b = Access::new();
        b.add_component_write(comp_id(1));
        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn no_conflict_different_components() {
        let mut a = Access::new();
        a.add_component_write(comp_id(1));
        let mut b = Access::new();
        b.add_component_write(comp_id(2));
        assert!(!a.conflicts_with(&b));
    }

    #[test]
    fn no_conflict_read_read_same_component() {
        let mut a = Access::new();
        a.add_component_read(comp_id(1));
        let mut b = Access::new();
        b.add_component_read(comp_id(1));
        assert!(!a.conflicts_with(&b));
    }

    #[test]
    fn resource_write_write_conflict() {
        let mut a = Access::new();
        a.add_resource_write(res_id::<ResA>());
        let mut b = Access::new();
        b.add_resource_write(res_id::<ResA>());
        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn resource_write_read_conflict() {
        let mut a = Access::new();
        a.add_resource_write(res_id::<ResA>());
        let mut b = Access::new();
        b.add_resource_read(res_id::<ResA>());
        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn resource_read_read_no_conflict() {
        let mut a = Access::new();
        a.add_resource_read(res_id::<ResA>());
        let mut b = Access::new();
        b.add_resource_read(res_id::<ResA>());
        assert!(!a.conflicts_with(&b));
    }

    #[test]
    fn mixed_component_conflict_resource_no_conflict() {
        let mut a = Access::new();
        a.add_component_write(comp_id(1));
        a.add_resource_read(res_id::<ResA>());

        let mut b = Access::new();
        b.add_component_read(comp_id(1));
        b.add_resource_read(res_id::<ResB>());

        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn empty_access_never_conflicts() {
        let a = Access::new();
        let b = Access::new();
        assert!(!a.conflicts_with(&b));

        let mut c = Access::new();
        c.add_component_write(comp_id(1));
        c.add_resource_write(res_id::<ResA>());
        assert!(!a.conflicts_with(&c));
        assert!(!c.conflicts_with(&a));
    }

    #[test]
    fn entity_allocator_write_write_conflict() {
        let mut a = Access::new();
        a.add_entity_allocator_write();
        let mut b = Access::new();
        b.add_entity_allocator_write();
        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn entity_allocator_read_write_conflict() {
        let mut a = Access::new();
        a.add_entity_allocator_read();
        let mut b = Access::new();
        b.add_entity_allocator_write();
        assert!(a.conflicts_with(&b));
        assert!(b.conflicts_with(&a));
    }

    #[test]
    fn world_structural_allocation_write_write_conflict() {
        let mut a = Access::new();
        a.add_world_structural_allocation_write();
        let mut b = Access::new();
        b.add_world_structural_allocation_write();
        assert!(a.conflicts_with(&b));
    }

    #[test]
    fn world_structural_allocation_read_write_conflict() {
        let mut a = Access::new();
        a.add_world_structural_allocation_read();
        let mut b = Access::new();
        b.add_world_structural_allocation_write();
        assert!(a.conflicts_with(&b));
        assert!(b.conflicts_with(&a));
    }

    #[test]
    fn logical_access_conflicts_only_with_matching_keys() {
        let key = LogicalAccessKey::new(7, 42);
        let other = LogicalAccessKey::new(7, 43);
        let mut writer = Access::new();
        writer.add_logical_write(key);
        let mut reader = Access::new();
        reader.add_logical_read(key);
        let mut unrelated = Access::new();
        unrelated.add_logical_write(other);

        assert!(writer.conflicts_with(&reader));
        assert!(reader.conflicts_with(&writer));
        assert!(!writer.conflicts_with(&unrelated));
    }

    #[test]
    fn logical_read_read_does_not_conflict() {
        let key = LogicalAccessKey::new(9, 11);
        let mut first = Access::new();
        first.add_logical_read(key);
        let mut second = Access::new();
        second.add_logical_read(key);

        assert!(!first.conflicts_with(&second));
    }

    #[test]
    fn merge_carries_logical_access() {
        let read = LogicalAccessKey::new(1, 2);
        let write = LogicalAccessKey::new(3, 4);
        let mut source = Access::new();
        source.add_logical_read(read);
        source.add_logical_write(write);
        let mut merged = Access::new();

        merged.merge(&source);

        assert!(merged.logical_reads().contains(&read));
        assert!(merged.logical_writes().contains(&write));
    }

    // --- access_set_snapshot ---

    #[test]
    fn access_set_snapshot() {
        use insta::assert_json_snapshot;

        let mut a = Access::new();
        a.add_component_read(comp_id(1));
        a.add_component_read(comp_id(2));
        a.add_component_write(comp_id(3));

        let mut b = Access::new();
        b.add_component_write(comp_id(1));
        b.add_resource_read(res_id::<ResA>());
        b.add_resource_write(res_id::<ResB>());

        let mut reads_a: Vec<usize> = a.component_reads().iter().map(|id| id.0).collect();
        reads_a.sort_unstable();
        let mut writes_a: Vec<usize> = a.component_writes().iter().map(|id| id.0).collect();
        writes_a.sort_unstable();

        let mut reads_b: Vec<usize> = b.component_reads().iter().map(|id| id.0).collect();
        reads_b.sort_unstable();
        let mut writes_b: Vec<usize> = b.component_writes().iter().map(|id| id.0).collect();
        writes_b.sort_unstable();

        assert_json_snapshot!("access_a_reads", reads_a);
        assert_json_snapshot!("access_a_writes", writes_a);
        assert_json_snapshot!("access_b_reads", reads_b);
        assert_json_snapshot!("access_b_writes", writes_b);
        assert_json_snapshot!("access_a_b_conflicts", a.conflicts_with(&b));
    }
}

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use proptest::prelude::*;

    fn make_access(reads: &[usize], writes: &[usize]) -> Access {
        let mut a = Access::new();
        let mut seen_reads = HashSet::new();
        let mut seen_writes = HashSet::new();
        for &r in reads {
            if seen_reads.insert(r) && !seen_writes.contains(&r) {
                a.add_component_read(ComponentTypeId(r));
            }
        }
        for &w in writes {
            if seen_writes.insert(w) && !seen_reads.contains(&w) {
                a.add_component_write(ComponentTypeId(w));
            }
        }
        a
    }

    proptest! {
        #[test]
        fn conflict_is_symmetric(
            reads_a in proptest::collection::vec(0usize..8, 0..4),
            writes_a in proptest::collection::vec(0usize..8, 0..4),
            reads_b in proptest::collection::vec(0usize..8, 0..4),
            writes_b in proptest::collection::vec(0usize..8, 0..4),
        ) {
            let a = make_access(&reads_a, &writes_a);
            let b = make_access(&reads_b, &writes_b);
            prop_assert_eq!(a.conflicts_with(&b), b.conflicts_with(&a));
        }
    }
}
