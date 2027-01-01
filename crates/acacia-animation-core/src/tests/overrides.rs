use acacia_core::Vector3;
use acacia_core::playback::PlaybackOwner;
use acacia_value::Value;
use glam::Vec3;

use crate::engine::{overrides_are_valid, release_owned_parameters, set_owned_parameter};
use crate::graph::{
    AnimationParameterKind, AnimationParameters, MAX_PARAMETER_OVERRIDES, OverriddenParameter, ParameterLayout,
};

const A: PlaybackOwner = acacia_core::engine::playback_owner_from_raw(1);
const B: PlaybackOwner = acacia_core::engine::playback_owner_from_raw(2);

fn layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    layout.bool_names.insert("armed".into(), 0);
    layout.int_names.insert("combo".into(), 0);
    layout.vec3_names.insert("aim".into(), 0);
    layout
}

struct Rig {
    layout: ParameterLayout,
    parameters: AnimationParameters,
    overrides: Vec<OverriddenParameter>,
}

impl Rig {
    fn new() -> Self {
        let layout = layout();
        let parameters = AnimationParameters::new(&layout);
        Self {
            layout,
            parameters,
            overrides: Vec::new(),
        }
    }

    fn speed(&self) -> f32 {
        self.parameters.float(0)
    }

    fn set_owned(&mut self, owner: PlaybackOwner, name: &str, value: Value) -> bool {
        set_owned_parameter(
            &mut self.overrides,
            &mut self.parameters,
            &self.layout,
            owner,
            name,
            value,
        )
    }

    fn set(&mut self, owner: PlaybackOwner, value: f32) {
        assert!(self.set_owned(owner, "speed", Value::from_f32(value)));
    }

    fn set_unowned(&mut self, value: f32) {
        assert!(self.parameters.set_float(&self.layout, "speed", value));
    }

    fn release(&mut self, owner: PlaybackOwner) {
        release_owned_parameters(&mut self.overrides, &mut self.parameters, &self.layout, owner);
    }
}

#[test]
fn an_override_leaves_with_its_owner_and_the_old_value_returns() {
    let mut rig = Rig::new();
    rig.set_unowned(3.0);
    rig.set(A, 7.0);
    assert_eq!(rig.speed(), 7.0);
    rig.release(A);
    assert_eq!(rig.speed(), 3.0);
    assert!(rig.overrides.is_empty());
}

#[test]
fn a_newer_unowned_write_stands_when_the_owner_exits() {
    let mut rig = Rig::new();
    rig.set(A, 7.0);
    rig.set_unowned(5.0);
    rig.release(A);
    assert_eq!(rig.speed(), 5.0);
    assert!(rig.overrides.is_empty());
}

#[test]
fn an_older_owner_leaving_does_not_overwrite_a_newer_owner() {
    let mut rig = Rig::new();
    rig.set(A, 7.0);
    rig.set(B, 9.0);
    rig.release(A);
    assert_eq!(rig.speed(), 9.0);
    rig.release(B);
    assert_eq!(rig.speed(), 0.0);
}

#[test]
fn the_newer_owner_leaving_reveals_the_older_one() {
    let mut rig = Rig::new();
    rig.set(A, 7.0);
    rig.set(B, 9.0);
    rig.release(B);
    assert_eq!(rig.speed(), 7.0);
    rig.release(A);
    assert_eq!(rig.speed(), 0.0);
}

#[test]
fn an_unowned_write_between_overrides_becomes_the_value_to_return_to() {
    let mut rig = Rig::new();
    rig.set(A, 7.0);
    rig.set_unowned(5.0);
    rig.set(B, 9.0);
    rig.release(A);
    assert_eq!(rig.speed(), 9.0);
    rig.release(B);
    assert_eq!(rig.speed(), 5.0);
}

#[test]
fn an_owner_writing_again_replaces_its_value_and_becomes_the_newest() {
    let mut rig = Rig::new();
    rig.set(A, 7.0);
    rig.set(B, 9.0);
    rig.set(A, 8.0);
    assert_eq!(rig.speed(), 8.0);
    rig.release(B);
    assert_eq!(rig.speed(), 8.0);
    rig.release(A);
    assert_eq!(rig.speed(), 0.0);
}

#[test]
fn every_kind_returns_to_its_old_value() {
    let mut rig = Rig::new();
    assert!(rig.set_owned(A, "armed", Value::Bool(true)));
    assert!(rig.set_owned(A, "combo", Value::Int(4)));
    assert!(rig.set_owned(A, "aim", Value::Vec3(Vector3::UNIT_X)));
    assert!(rig.parameters.bool_val(0));
    assert_eq!(rig.parameters.int(0), 4);
    assert_eq!(rig.parameters.vec3(0), Vec3::X);
    rig.release(A);
    assert!(!rig.parameters.bool_val(0));
    assert_eq!(rig.parameters.int(0), 0);
    assert_eq!(rig.parameters.vec3(0), Vec3::ZERO);
}

#[test]
fn invalid_writes_change_nothing() {
    let mut rig = Rig::new();
    let float = Value::from_f32(1.0);
    assert!(!rig.set_owned(PlaybackOwner::NONE, "speed", float.clone()));
    assert!(!rig.set_owned(A, "missing", float.clone()));
    assert!(!rig.set_owned(A, "armed", float));
    assert!(!rig.set_owned(A, "speed", Value::from_f32(f32::NAN)));
    assert!(rig.overrides.is_empty());
    assert_eq!(rig.speed(), 0.0);
}

#[test]
fn owned_values_are_bounded_but_an_owner_can_still_update_its_own() {
    let mut rig = Rig::new();
    for owner in 1..=MAX_PARAMETER_OVERRIDES as u64 {
        rig.set(acacia_core::engine::playback_owner_from_raw(owner), owner as f32);
    }
    let late = acacia_core::engine::playback_owner_from_raw(1000);
    assert!(!rig.set_owned(late, "speed", Value::from_f32(1.0)));
    rig.set(A, 2.0);
    assert_eq!(rig.speed(), 2.0);
}

#[test]
fn malformed_override_lists_are_refused() {
    let base = Value::from_f32(0.0);
    let valid = OverriddenParameter {
        name: "speed".into(),
        base,
        entries: vec![(A, Value::from_f32(1.0))],
    };
    assert!(overrides_are_valid(std::slice::from_ref(&valid)));
    for mutate in [
        |stack: &mut OverriddenParameter| stack.entries.clear(),
        |stack: &mut OverriddenParameter| stack.entries[0].0 = PlaybackOwner::NONE,
        |stack: &mut OverriddenParameter| stack.entries[0].1 = Value::Int(1),
        |stack: &mut OverriddenParameter| stack.entries[0].1 = Value::from_f32(f32::NAN),
        |stack: &mut OverriddenParameter| stack.base = Value::from_f32(f32::INFINITY),
    ] {
        let mut stack = valid.clone();
        mutate(&mut stack);
        assert!(!overrides_are_valid(&[stack]));
    }
    let too_many = vec![valid; MAX_PARAMETER_OVERRIDES + 1];
    assert!(!overrides_are_valid(&too_many));
}

#[test]
fn a_layout_says_how_it_declares_a_name() {
    let mut layout = layout();
    layout.trigger_names.insert("go".into(), 0);

    assert_eq!(layout.kind_of("speed"), Some(AnimationParameterKind::Float));
    assert_eq!(layout.kind_of("armed"), Some(AnimationParameterKind::Bool));
    assert_eq!(layout.kind_of("combo"), Some(AnimationParameterKind::Int));
    assert_eq!(layout.kind_of("go"), Some(AnimationParameterKind::Trigger));
    assert_eq!(layout.kind_of("aim"), Some(AnimationParameterKind::Vec3));
    assert_eq!(layout.kind_of("nope"), None);
}
