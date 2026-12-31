use crate::graph::{AnimationParameterName, AnimatorParameterLayout, ParameterLayout};

fn name(text: &str) -> AnimationParameterName {
    AnimationParameterName::new(text)
}

/// Two parameters of every kind, in an order that is not the order of their
/// names, and one name, `shared`, that a float and an int both carry.
fn layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 1);
    layout.float_names.insert("lean".into(), 0);
    layout.float_names.insert("shared".into(), 2);
    layout.bool_names.insert("grounded".into(), 1);
    layout.bool_names.insert("armed".into(), 0);
    layout.int_names.insert("combo".into(), 1);
    layout.int_names.insert("shared".into(), 0);
    layout.trigger_names.insert("jump".into(), 1);
    layout.trigger_names.insert("attack".into(), 0);
    layout.vec3_names.insert("aim".into(), 1);
    layout.vec3_names.insert("look".into(), 0);
    layout
}

#[test]
fn an_interned_name_finds_the_index_its_kind_gives_it() {
    let indexed = AnimatorParameterLayout::new(layout());

    assert_eq!(indexed.float_index(name("speed")), Some(1));
    assert_eq!(indexed.float_index(name("lean")), Some(0));
    assert_eq!(indexed.float_index(name("shared")), Some(2));
    assert_eq!(indexed.bool_index(name("grounded")), Some(1));
    assert_eq!(indexed.bool_index(name("armed")), Some(0));
    assert_eq!(indexed.int_index(name("combo")), Some(1));
    assert_eq!(indexed.int_index(name("shared")), Some(0));
    assert_eq!(indexed.trigger_index(name("jump")), Some(1));
    assert_eq!(indexed.trigger_index(name("attack")), Some(0));
    assert_eq!(indexed.vec3_index(name("aim")), Some(1));
    assert_eq!(indexed.vec3_index(name("look")), Some(0));
    assert_eq!(indexed, layout());
}

#[test]
fn a_name_of_another_kind_or_of_no_parameter_finds_nothing() {
    let indexed = AnimatorParameterLayout::new(layout());

    assert_eq!(indexed.float_index(name("armed")), None);
    assert_eq!(indexed.bool_index(name("speed")), None);
    assert_eq!(indexed.int_index(name("jump")), None);
    assert_eq!(indexed.trigger_index(name("aim")), None);
    assert_eq!(indexed.vec3_index(name("combo")), None);
    assert_eq!(indexed.float_index(name("a name no graph declares")), None);
    assert_eq!(indexed.float_index(AnimationParameterName::from_raw(0)), None);
    assert_eq!(indexed.float_index(AnimationParameterName::from_raw(u32::MAX)), None);

    let empty = AnimatorParameterLayout::default();
    assert_eq!(empty.float_index(name("speed")), None);
    assert_eq!(empty.vec3_index(name("aim")), None);
    assert_ne!(empty, layout());
}
