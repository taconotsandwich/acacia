use super::*;
use alloc::vec::Vec;

fn comp_id(n: usize) -> ComponentTypeId {
    ComponentTypeId::from_raw_unchecked(n)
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
fn world_structural_allocation_read_is_reported_once_declared() {
    let mut access = Access::new();
    assert!(!access.reads_world_structural_allocation());
    access.add_world_structural_allocation_read();
    assert!(access.reads_world_structural_allocation());
    assert!(!access.writes_world_structural_allocation());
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

    let mut reads_a: Vec<usize> = a.component_reads().iter().map(|id| id.value()).collect();
    reads_a.sort_unstable();
    let mut writes_a: Vec<usize> = a.component_writes().iter().map(|id| id.value()).collect();
    writes_a.sort_unstable();

    let mut reads_b: Vec<usize> = b.component_reads().iter().map(|id| id.value()).collect();
    reads_b.sort_unstable();
    let mut writes_b: Vec<usize> = b.component_writes().iter().map(|id| id.value()).collect();
    writes_b.sort_unstable();

    let mut settings = insta::Settings::clone_current();
    settings.set_snapshot_path("../snapshots");
    settings.bind(|| {
        assert_json_snapshot!("access_a_reads", reads_a);
        assert_json_snapshot!("access_a_writes", writes_a);
        assert_json_snapshot!("access_b_reads", reads_b);
        assert_json_snapshot!("access_b_writes", writes_b);
        assert_json_snapshot!("access_a_b_conflicts", a.conflicts_with(&b));
    });
}

#[test]
fn allocator_access_does_not_conflict_with_unrelated_access() {
    let mut allocator_reader = Access::new();
    allocator_reader.add_entity_allocator_read();
    let mut allocator_writer = Access::new();
    allocator_writer.add_entity_allocator_write();
    let mut structural_writer = Access::new();
    structural_writer.add_world_structural_allocation_write();
    let mut component_writer = Access::new();
    component_writer.add_component_write(comp_id(17));

    for allocator in [&allocator_reader, &allocator_writer] {
        for unrelated in [&Access::new(), &structural_writer, &component_writer] {
            assert!(!allocator.conflicts_with(unrelated));
            assert!(!unrelated.conflicts_with(allocator));
        }
    }
    assert!(!allocator_reader.conflicts_with(&allocator_reader));
}
