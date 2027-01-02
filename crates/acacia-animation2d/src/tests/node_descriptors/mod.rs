use super::*;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};

use crate::clip::SpriteAnimationClip;

/// The registry name for the animator now lives on the derive.
const SCHEMA_NAME: &str = SpriteAnimator::COMPONENT_NAME;

/// The `DescriptorId` and both `FieldId`s of `SpriteAnimator`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files, the editor's
/// animation view and the managed side address this component and its fields by
/// them. They are the values the hand-written descriptor produced before the
/// derive replaced it, so a change to the descriptor key, a field name or the
/// field order that would silently re-seed them fails here instead of in the
/// field.
const DESCRIPTOR_PIN: &str = "\
key acacia.animation.SpriteAnimator
id cd6d225a-fc05-5ead-8897-c11488ecd1cc
field 0 Clip
  id bc563dfd-c6b3-5284-97ee-ce4b13f0f43f
field 1 Speed
  id d97838a3-6bad-50bc-b5b6-22dc1890ff39
field 2 Clock
  id 5ccc1bac-2d47-522d-95d2-984077d9ec35
";

/// The authored table a freshly added animator starts from: no clip bound and
/// the authored rate, which is also what a node file carrying neither key
/// decodes to.
const DEFAULT_VALUE_PIN: &str = "\
table
  Clip = string \"00000000-0000-0000-0000-000000000000\"
  Clock = string \"game\"
  Speed = float 1.0
";

fn fresh_world_and_registry() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    world.register_component::<SpriteAnimator>("SpriteAnimator");
    let mut registry = NodeComponentRegistry::new();
    register_sprite_animator_descriptor(&mut registry);
    (world, registry)
}

/// Decode `table` onto a fresh entity and hand back what it produced.
fn decode(table: Table) -> Result<SpriteAnimator, String> {
    decode_value(&Value::Table(table))
}

fn decode_value(value: &Value) -> Result<SpriteAnimator, String> {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    match (descriptor.deserialize_fn)(&mut world, entity, value) {
        Ok(()) => Ok(world
            .get_component::<SpriteAnimator>(entity)
            .expect("a decode that succeeded added the component")
            .clone()),
        Err(error) => {
            assert!(world.get_component::<SpriteAnimator>(entity).is_none());
            Err(error.to_string())
        }
    }
}

fn authored(clip: &str, speed: Value) -> Table {
    let mut table = Table::new();
    table.insert("Clip".into(), Value::String(clip.to_string()));
    table.insert("Speed".into(), speed);
    table
}

#[test]
fn descriptor_round_trips() {
    let (mut world, registry) = fresh_world_and_registry();

    let anim_id = AssetId::new();
    let e = world.spawn();
    let mut p = SpriteAnimator::new(Handle::<SpriteAnimationClip>::new(anim_id));
    p.set_speed(2.0).unwrap();
    world.add_component(e, p);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();

    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let p2 = world.get_component::<SpriteAnimator>(loaded).unwrap();
    assert_eq!(p2.animation().id(), anim_id);
    assert_eq!(p2.speed(), 2.0);
    // Runtime cursor is reset on deserialize.
    assert_eq!(p2.time(), 0.0);
    assert!(!p2.is_playing());
}

#[test]
fn descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&SpriteAnimator::component_descriptor()),
        DESCRIPTOR_PIN
    );
}

#[test]
fn authored_default_is_unchanged() {
    assert_eq!(
        value_report(&SpriteAnimator::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

/// A table carrying neither key decodes to an unbound animator running at the
/// authored rate, not to the leaf types' own zeroes: an animator authored
/// without `Speed` still plays when a script starts it.
#[test]
fn absent_keys_decode_to_an_unbound_animator_at_full_speed() {
    let animator = decode(Table::new()).expect("an animator authored with no keys decodes");

    assert_eq!(animator.animation().id(), AssetId::NIL);
    assert_eq!(animator.speed(), 1.0);
    assert_eq!(animator.clock(), acacia_core::ClockId::GAME);
    assert_eq!(animator.time(), 0.0);
    assert!(!animator.is_playing());
}

#[test]
fn clock_round_trips_and_rejects_invalid_names() {
    let mut table = authored(&AssetId::new().to_string(), Value::Float(1.0));
    table.insert("Clock".into(), Value::String("cutscene".into()));
    let animator = decode(table).expect("valid custom clock decodes");
    assert_eq!(animator.clock(), acacia_core::ClockId::new("cutscene").unwrap());

    let mut invalid = Table::new();
    invalid.insert("Clock".into(), Value::String("".into()));
    assert!(decode(invalid).is_err());

    let mut trimmed = Table::new();
    trimmed.insert("Clock".into(), Value::String(" ui ".into()));
    assert!(decode(trimmed).is_err());
}

/// The clip binds by asset id and the handle stays detached: decoding mints an
/// unloaded handle rather than resolving anything against a world.
#[test]
fn clip_binds_the_authored_asset_id_to_an_unloaded_handle() {
    let id = AssetId::new();
    let animator = decode(authored(&id.to_string(), Value::Float(1.0))).expect("a bound clip");

    assert_eq!(animator.animation().id(), id);
    assert!(animator.animation().get().is_none());
}

/// `Speed` reads as a float and widens an integer, which is what the
/// hand-written decoder's shared float accessor did.
#[test]
fn speed_accepts_a_float_or_an_integer() {
    let id = AssetId::new().to_string();

    for (authored_speed, expected) in [
        (Value::Float(2.5), 2.5_f32),
        (Value::Float(-1.0), -1.0),
        (Value::Float(0.0), 0.0),
        (Value::Integer(3), 3.0),
        (Value::Integer(-2), -2.0),
    ] {
        let animator = decode(authored(&id, authored_speed.clone()))
            .unwrap_or_else(|error| panic!("{authored_speed:?} reported {error}"));
        assert_eq!(animator.speed(), expected);
    }
}

/// Anything that is not a number is refused, with the wording the hand-written
/// decoder used.
#[test]
fn speed_refuses_anything_but_a_number() {
    let id = AssetId::new().to_string();

    for authored_speed in [
        Value::Boolean(true),
        Value::String("2.0".to_string()),
        Value::Array(vec![Value::Float(2.0)]),
        Value::Table(Table::new()),
    ] {
        let error = decode(authored(&id, authored_speed.clone())).expect_err("only a number sets a playback rate");

        assert!(
            error.contains("field 'Speed' must be a float"),
            "{authored_speed:?} reported {error}"
        );
    }
}

/// The clip key takes an asset id string: another value kind and a malformed id
/// are refused separately, each with its own wording.
#[test]
fn clip_refuses_a_non_string_and_a_malformed_id() {
    for authored_clip in [Value::Integer(7), Value::Boolean(false), Value::Table(Table::new())] {
        let mut table = Table::new();
        table.insert("Clip".into(), authored_clip.clone());
        let error = decode(table).expect_err("only a string names a clip");

        assert!(
            error.contains("field 'Clip' must be an asset id string"),
            "{authored_clip:?} reported {error}"
        );
    }

    let mut table = Table::new();
    table.insert("Clip".into(), Value::String("not-an-asset-id".to_string()));
    let error = decode(table).expect_err("only a well-formed id names a clip");

    assert!(error.contains("field 'Clip' must be a valid asset id"), "{error}");
}

/// Key lookup is exact: a lower-case spelling is not the authored key, so it is
/// ignored and the field takes its missing-key default.
#[test]
fn misspelled_keys_take_the_missing_key_defaults() {
    let mut table = Table::new();
    table.insert("clip".into(), Value::String(AssetId::new().to_string()));
    table.insert("speed".into(), Value::Float(4.0));

    let animator = decode(table).expect("unknown keys are ignored, not refused");

    assert_eq!(animator.animation().id(), AssetId::NIL);
    assert_eq!(animator.speed(), 1.0);
}

#[test]
fn rejects_non_table_value() {
    let error = decode_value(&Value::Integer(42)).expect_err("an animator is authored as a table");

    assert!(error.contains("expected value table"), "{error}");
}
