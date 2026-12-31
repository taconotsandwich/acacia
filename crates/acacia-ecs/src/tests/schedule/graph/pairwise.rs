use alloc::vec::Vec;
use core::any::TypeId;

use acacia_core::{ComponentTypeId, DependencyGraph};

use crate::query::access::{Access, LogicalAccessKey};
use crate::schedule::graph::SystemGraph;

/// The graph the conflict rule defines: every pair is asked directly.
fn pairwise_graph(accesses: &[&Access], exclusive: &[bool], extra_edges: &[(usize, usize)]) -> DependencyGraph {
    let mut edges = Vec::new();
    for i in 0..accesses.len() {
        for j in (i + 1)..accesses.len() {
            if exclusive[i] || exclusive[j] || accesses[i].conflicts_with(accesses[j]) {
                edges.push((i, j));
            }
        }
    }
    edges.extend_from_slice(extra_edges);
    DependencyGraph::new(accesses.len(), edges).unwrap()
}

fn assert_built_like_pairwise(accesses: &[Access], exclusive: &[bool], extra_edges: &[(usize, usize)]) {
    let accesses: Vec<&Access> = accesses.iter().collect();
    let expected = pairwise_graph(&accesses, exclusive, extra_edges);
    let built = SystemGraph::build_with_extra_edges(&accesses, exclusive, extra_edges);

    assert_eq!(built.graph, expected);
    assert_eq!(built.graph.topological_order(), expected.topological_order());
    assert_eq!(built.is_serial(), expected.has_unique_topological_order().unwrap());
    for index in 0..accesses.len() {
        assert_eq!(built.dependencies(index), expected.dependencies(index));
        assert_eq!(built.dependents(index), expected.dependents(index));
        assert_eq!(built.in_degree(index), expected.in_degree(index));
    }
}

fn logical(reads: &[u64], writes: &[u64]) -> Access {
    let mut access = Access::new();
    for &key in reads {
        access.add_logical_read(LogicalAccessKey::new(7, key));
    }
    for &key in writes {
        access.add_logical_write(LogicalAccessKey::new(7, key));
    }
    access
}

/// A repeatable stream of numbers below `bound`.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % bound
    }
}

fn resource(index: u64) -> TypeId {
    match index {
        0 => TypeId::of::<u8>(),
        1 => TypeId::of::<u16>(),
        2 => TypeId::of::<u32>(),
        _ => TypeId::of::<u64>(),
    }
}

/// An access over every kind of key, each kind drawn from a few values so
/// that systems share keys often.
fn mixed_access(numbers: &mut Numbers) -> Access {
    let mut access = Access::new();
    for id in 0..5 {
        match numbers.below(6) {
            0 => access.add_component_read(ComponentTypeId::from_raw_unchecked(id)),
            1 => access.add_component_write(ComponentTypeId::from_raw_unchecked(id)),
            _ => {}
        }
    }
    for index in 0..4 {
        match numbers.below(8) {
            0 => access.add_resource_read(resource(index)),
            1 => access.add_resource_write(resource(index)),
            _ => {}
        }
    }
    for index in 0..4 {
        let pick = numbers.below(12);
        if pick == 0 || pick == 2 {
            access.add_event_read(resource(index));
        }
        if pick == 1 || pick == 2 {
            access.add_event_write(resource(index));
        }
    }
    for key in 0..4 {
        match numbers.below(8) {
            0 => access.add_logical_read(LogicalAccessKey::new(key % 2, key)),
            1 => access.add_logical_write(LogicalAccessKey::new(key % 2, key)),
            _ => {}
        }
    }
    match numbers.below(16) {
        0 => access.add_entity_allocator_read(),
        1 => access.add_entity_allocator_write(),
        _ => {}
    }
    match numbers.below(16) {
        0 => access.add_world_structural_allocation_read(),
        1 => access.add_world_structural_allocation_write(),
        _ => {}
    }
    access
}

#[test]
fn systems_in_conflict_groups_build_the_pairwise_graph() {
    let accesses: Vec<Access> = (0..256_u64).map(|index| logical(&[], &[index % 64])).collect();
    assert_built_like_pairwise(&accesses, &[false; 256], &[]);
}

#[test]
fn systems_writing_one_key_build_the_pairwise_graph() {
    let accesses: Vec<Access> = (0..256_u64)
        .map(|index| logical(&[], &[u64::from(index == 0)]))
        .collect();
    assert_built_like_pairwise(&accesses, &[false; 256], &[]);
}

#[test]
fn engine_shaped_phases_build_the_pairwise_graph() {
    let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
    for (declared, exclusive) in [(8, 35), (29, 5), (13, 8), (10, 34), (40, 41), (1, 1), (1, 3)] {
        let mut accesses = Vec::new();
        for _ in 0..declared {
            let mut reads: Vec<u64> = (0..4).map(|_| numbers.below(96)).collect();
            reads.sort_unstable();
            reads.dedup();
            accesses.push(logical(&reads, &[1_000 + numbers.below(96)]));
        }
        accesses.resize_with(declared + exclusive, Access::new);
        let mut flags = alloc::vec![false; declared];
        flags.resize(declared + exclusive, true);
        assert_built_like_pairwise(&accesses, &flags, &[]);
    }
}

#[test]
fn mixed_accesses_barriers_and_set_edges_build_the_pairwise_graph() {
    let mut numbers = Numbers(1);
    for round in 0..64 {
        let count = 1 + numbers.below(40) as usize;
        let accesses: Vec<Access> = (0..count).map(|_| mixed_access(&mut numbers)).collect();
        let exclusive: Vec<bool> = (0..count).map(|_| numbers.below(8) == 0).collect();
        let mut extra_edges = Vec::new();
        for _ in 0..numbers.below(6) {
            let from = numbers.below(count as u64) as usize;
            let to = numbers.below(count as u64) as usize;
            // Only forward edges, repeated ones among them, keep the graph
            // free of cycles whatever the round draws.
            if from < to {
                extra_edges.push((from, to));
                if round % 2 == 0 {
                    extra_edges.push((from, to));
                }
            }
        }
        assert_built_like_pairwise(&accesses, &exclusive, &extra_edges);
    }
}

#[test]
fn event_read_and_written_by_one_system_links_it_to_others_only() {
    let mut both = Access::new();
    both.add_event_read(TypeId::of::<u8>());
    both.add_event_write(TypeId::of::<u8>());
    let mut reader = Access::new();
    reader.add_event_read(TypeId::of::<u8>());

    let graph = SystemGraph::build(&[&reader, &both, &reader, &both], &[false; 4]);
    assert_eq!(graph.dependencies(0), &[] as &[usize]);
    assert_eq!(graph.dependencies(1), &[0]);
    assert_eq!(graph.dependencies(2), &[1]);
    assert_eq!(graph.dependencies(3), &[0, 1, 2]);
    assert_built_like_pairwise(&[reader.clone(), both.clone(), reader, both], &[false; 4], &[]);
}

#[test]
fn systems_across_a_barrier_keep_their_own_edge() {
    let writer = logical(&[], &[1]);
    let graph = SystemGraph::build(&[&writer, &Access::new(), &writer], &[false, true, false]);
    assert_eq!(graph.dependencies(1), &[0]);
    assert_eq!(graph.dependencies(2), &[0, 1]);
    assert_eq!(graph.dependents(0), &[1, 2]);
}
