//! The one-level chain warns once per sub-emitter when a child effect
//! authors sub-emitters of its own.

use super::*;
use crate::test_support::logged;

/// The chain-limit warnings among `logs`.
fn chain_warnings(logs: &[(tracing::Level, String)]) -> usize {
    logs.iter()
        .filter(|(level, message)| {
            *level == tracing::Level::WARN && message.contains("sub-emitter chains stop after one level")
        })
        .count()
}

#[test]
fn a_nested_child_warns_once_per_sub_emitter() {
    let parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Birth, child_ref(), 2)]);
    let mut nested = child_effect();
    nested.sub_emitters = vec![sub(SubEmitterEventDesc::Birth, child_ref(), 5)];
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    let logs = logged(|| {
        for _ in 0..3 {
            step(&mut emitter, &parent);
            release_children(&mut emitter, &parent, &[Some(&nested)]);
        }
    });
    assert_eq!(chain_warnings(&logs), 1, "{logs:?}");
}

#[test]
fn a_child_without_sub_emitters_warns_nothing() {
    let parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Birth, child_ref(), 2)]);
    let flat = child_effect();
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    let logs = logged(|| {
        step(&mut emitter, &parent);
        release_children(&mut emitter, &parent, &[Some(&flat)]);
    });
    assert_eq!(chain_warnings(&logs), 0, "{logs:?}");
    assert_eq!(emitter.sub_emitter_particle_count(), 2, "the child was released");
}
