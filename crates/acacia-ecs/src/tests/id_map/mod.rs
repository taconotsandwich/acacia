use super::*;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use core::hash::BuildHasher;

const BUCKETS: u64 = 1024;

fn buckets_used(keys: impl Iterator<Item = impl core::hash::Hash>) -> usize {
    let hasher = BuildHasherDefault::<IdHasher>::default();
    let mut used = [false; BUCKETS as usize];
    for key in keys {
        used[(hasher.hash_one(key) % BUCKETS) as usize] = true;
    }
    used.iter().filter(|used| **used).count()
}

#[test]
fn entities_that_differ_only_in_index_spread_over_the_buckets() {
    assert!(buckets_used((0..1024).map(|index| Entity::new(index, 1))) >= 512);
}

#[test]
fn entities_that_differ_only_in_generation_spread_over_the_buckets() {
    assert!(buckets_used((1..=1024).map(|generation| Entity::new(7, generation))) >= 342);
}

#[test]
fn pairs_of_ids_spread_over_the_buckets_by_either_half() {
    let entity = Entity::new(7, 1);
    assert!(buckets_used((1..=1024u64).map(|second| (entity, second))) >= 512);
    assert!(buckets_used((0..1024).map(|index| (Entity::new(index, 1), u64::MAX))) >= 512);
}

#[test]
fn entities_paired_with_one_name_spread_over_the_buckets() {
    let name = "acacia.animation2d.animator2d";
    assert!(buckets_used((0..1024).map(|index| (Entity::new(index, 1), name))) >= 512);
}

#[test]
fn every_byte_of_a_name_and_its_length_change_the_hash() {
    let hasher = BuildHasherDefault::<IdHasher>::default();
    let name = *b"component.overlay";
    for length in 0..name.len() {
        assert_ne!(hasher.hash_one(&name[..length]), hasher.hash_one(&name[..=length]));
        let mut changed = name;
        changed[length] ^= 1;
        assert_ne!(
            hasher.hash_one(&name[..]),
            hasher.hash_one(&changed[..]),
            "byte {length}"
        );
    }
}
