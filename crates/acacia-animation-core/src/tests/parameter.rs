use glam::Vec3;

use crate::graph::{AnimationParameters, ParameterLayout};

fn sample_layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    layout.float_names.insert("blend".into(), 1);
    layout.bool_names.insert("grounded".into(), 0);
    layout.int_names.insert("combo".into(), 0);
    layout.trigger_names.insert("jump".into(), 0);
    layout.trigger_names.insert("attack".into(), 1);
    layout.vec3_names.insert("aim_dir".into(), 0);
    layout
}

#[test]
fn test_parameter_layout_indices() {
    let layout = sample_layout();

    assert_eq!(layout.float_index("speed"), Some(0));
    assert_eq!(layout.float_index("blend"), Some(1));
    assert_eq!(layout.float_index("missing"), None);

    assert_eq!(layout.bool_index("grounded"), Some(0));
    assert_eq!(layout.int_index("combo"), Some(0));
    assert_eq!(layout.trigger_index("jump"), Some(0));
    assert_eq!(layout.trigger_index("attack"), Some(1));
    assert_eq!(layout.vec3_index("aim_dir"), Some(0));

    assert_eq!(layout.float_count(), 2);
    assert_eq!(layout.bool_count(), 1);
    assert_eq!(layout.int_count(), 1);
    assert_eq!(layout.trigger_count(), 2);
    assert_eq!(layout.vec3_count(), 1);
}

#[test]
fn test_animation_parameters_defaults() {
    let layout = sample_layout();
    let params = AnimationParameters::new(&layout);

    assert_eq!(params.floats.len(), 2);
    assert_eq!(params.bools.len(), 1);
    assert_eq!(params.ints.len(), 1);
    assert_eq!(params.triggers.len(), 2);
    assert_eq!(params.vec3s.len(), 1);

    assert_eq!(params.float(0), 0.0);
    assert_eq!(params.float(1), 0.0);
    assert!(!params.bool_val(0));
    assert_eq!(params.int(0), 0);
    assert!(!params.trigger(0));
    assert!(!params.trigger(1));
    assert_eq!(params.vec3(0), Vec3::ZERO);
}

#[test]
fn trigger_parameter_starts_false() {
    let mut layout = ParameterLayout::default();
    layout.trigger_names.insert("fire".into(), 0);

    let params = AnimationParameters::new(&layout);

    assert!(!params.trigger(layout.trigger_index("fire").unwrap()));
}

#[test]
fn short_parameter_defaults_fall_back_to_zero() {
    let mut layout = ParameterLayout {
        float_defaults: vec![1.25],
        bool_defaults: vec![true],
        int_defaults: vec![-2],
        vec3_defaults: vec![Vec3::ONE],
        ..ParameterLayout::default()
    };
    layout.float_names.insert("float_default".into(), 0);
    layout.float_names.insert("float_fallback".into(), 1);
    layout.bool_names.insert("bool_default".into(), 0);
    layout.bool_names.insert("bool_fallback".into(), 1);
    layout.int_names.insert("int_default".into(), 0);
    layout.int_names.insert("int_fallback".into(), 1);
    layout.vec3_names.insert("vec3_default".into(), 0);
    layout.vec3_names.insert("vec3_fallback".into(), 1);

    let params = AnimationParameters::new(&layout);

    assert_eq!(params.floats, vec![1.25, 0.0]);
    assert_eq!(params.bools, vec![true, false]);
    assert_eq!(params.ints, vec![-2, 0]);
    assert_eq!(params.vec3s, vec![Vec3::ONE, Vec3::ZERO]);
}

#[test]
fn test_set_get_float() {
    let layout = sample_layout();
    let mut params = AnimationParameters::new(&layout);

    assert!(params.set_float(&layout, "speed", 3.5));
    assert_eq!(params.float(0), 3.5);

    assert!(params.set_float(&layout, "blend", 0.75));
    assert_eq!(params.float(1), 0.75);
}

#[test]
fn test_set_get_bool() {
    let layout = sample_layout();
    let mut params = AnimationParameters::new(&layout);

    assert!(params.set_bool(&layout, "grounded", true));
    assert!(params.bool_val(0));

    assert!(params.set_bool(&layout, "grounded", false));
    assert!(!params.bool_val(0));
}

#[test]
fn test_trigger_auto_reset() {
    let layout = sample_layout();
    let mut params = AnimationParameters::new(&layout);

    assert!(params.set_trigger(&layout, "jump"));
    assert!(params.trigger(0));
    assert!(!params.trigger(1));

    params.reset_triggers();
    assert!(!params.trigger(0));
    assert!(!params.trigger(1));
}

#[test]
fn test_set_unknown_name_returns_false() {
    let layout = sample_layout();
    let mut params = AnimationParameters::new(&layout);

    assert!(!params.set_float(&layout, "nonexistent", 1.0));
    assert!(!params.set_bool(&layout, "nonexistent", true));
    assert!(!params.set_int(&layout, "nonexistent", 42));
    assert!(!params.set_trigger(&layout, "nonexistent"));
    assert!(!params.set_vec3(&layout, "nonexistent", Vec3::ONE));
}

#[test]
fn parameter_revision_changes_only_when_a_value_changes() {
    let layout = sample_layout();
    let mut params = AnimationParameters::new(&layout);
    let initial = params.revision();

    assert!(params.set_float(&layout, "speed", 0.0));
    assert!(params.set_bool(&layout, "grounded", false));
    assert!(params.set_int(&layout, "combo", 0));
    assert!(params.set_vec3(&layout, "aim_dir", Vec3::ZERO));
    assert_eq!(params.revision(), initial);

    assert!(params.set_float(&layout, "speed", 1.0));
    let changed = params.revision();
    assert_ne!(changed, initial);
    assert!(params.set_float(&layout, "speed", 1.0));
    assert_eq!(params.revision(), changed);

    assert!(params.set_trigger(&layout, "jump"));
    let triggered = params.revision();
    assert_ne!(triggered, changed);
    assert!(params.set_trigger(&layout, "jump"));
    assert_eq!(params.revision(), triggered);
}
