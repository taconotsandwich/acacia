//! A script whose type an edit takes away waits through the reloads with every
//! value it had, and comes back whole.

use super::reload_edits::Game;
use super::waiting_scripts::{LIVE, UNBINDABLE, author, with_diagnostics};
use super::*;
use acacia_binary::{Table, Value, binary_value::decode_table};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_script_fields::{PendingScriptFieldOrigin, PendingScriptFields};

use crate::managed_scripts::test_support::{enter_managed_play_test, start_managed_play};
use crate::{ManagedPlayError, ManagedPlayReloadError};

pub(super) const CHANGED: &str = "ScriptTestAssembly.ChangedScript";
/// The edit that takes [`CHANGED`] out of the assembly.
pub(super) const REMOVED: &str = "CHANGED_SCRIPT_REMOVED";
/// The edit that gives [`CHANGED`] the field `Armor` in place of `Speed`.
pub(super) const OTHER_FIELDS: &str = "CHANGED_SCRIPT_FIELDS";

const WRITER: &str = "ScriptTestAssembly.ReferenceWriter";
pub(super) const AURA: &str = "ScriptTestAssembly.AuraScript";
/// The edit that takes [`AURA`] out of the assembly.
const AURA_REMOVED: &str = "AURA_SCRIPT_REMOVED";
/// `AuraScript.StoredStrength`: what the reference holds that it stores.
const STORED_STRENGTH: i64 = 4;

/// A game with [`LIVE`] and an enabled [`CHANGED`] on its first node and a
/// disabled [`CHANGED`] on its second.
fn play() -> Game {
    let mut game = Game::play(|world, [enabled, disabled]| {
        author(world, enabled, LIVE, "Speed", Value::Float(7.5), true);
        author(world, enabled, CHANGED, "Speed", Value::Float(2.5), true);
        author(world, disabled, CHANGED, "Speed", Value::Float(3.5), false);
    });
    game.run_frame();
    game
}

/// Build the scripts as `edit` leaves them.
pub(super) fn build(game: &Game, edit: Option<&str>) {
    match edit {
        None => game.scripts.install(build_managed_reference_scripts().path(), |_| true),
        Some(edit) => game.scripts.install(stage_test_assembly(Some(edit)).path(), |_| true),
    }
}

pub(super) fn is_enabled(game: &Game, entity: Entity, script: &str) -> bool {
    let field_map = game
        .app
        .world
        .resource::<acacia_script_fields::field_map::FieldMapResource>();
    let type_id = field_map.get_by_name(script).expect("the script's metadata").type_id;
    acacia_scripting_core::managed_component::is_enabled(
        &game.app.world,
        entity,
        acacia_scripting_core::ScriptTypeId::from_raw_unchecked(type_id),
    )
}

/// The fields and the enabled flag of the script `script` that waits on
/// `entity`.
pub(super) fn waiting(world: &World, entity: Entity, script: &str) -> Option<(Table, bool)> {
    let pending = world.get_component::<PendingScriptFields>(entity)?;
    let fields = pending.scripts.get(script)?;
    assert_eq!(pending.origin(script), Some(PendingScriptFieldOrigin::AuthoredFields));
    Some((decode_table(fields).unwrap(), pending.is_enabled(script).unwrap()))
}

/// What a save of the game holds of the script `script` of `entity`.
fn saved(game: &Game, entity: Entity, script: &str) -> Value {
    let world = &game.app.world;
    let id = world.get_entity_id(entity).expect("a node has an ID");
    let mut file = acacia_node::save_world_node(world, id, "Game", &game.nodes).expect("the game saves");
    let node = file
        .nodes
        .iter_mut()
        .find(|node| node.id == id)
        .expect("the node is saved");
    node.scripts.remove(script).expect("the script is saved")
}

/// `fields` once `Awake` has run again.
pub(super) fn awoken(mut fields: Table) -> Table {
    let Some(Value::Integer(count)) = fields.get_mut("AwakeCount") else {
        panic!("no AwakeCount in {fields:?}");
    };
    *count += 1;
    fields
}

fn renamed_fields(mut fields: Table) -> Table {
    fields.remove("Speed").expect("the field the edit removes");
    fields.insert("Armor".to_owned(), Value::Integer(12));
    fields
}

#[test]
fn a_script_whose_type_goes_waits_and_comes_back_whole() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = play();
    let [enabled, disabled] = game.nodes;
    let neighbour = game.fields(enabled, LIVE);
    let before = [enabled, disabled].map(|entity| game.fields(entity, CHANGED));
    assert_eq!(before[0]["Health"], Value::Integer(10));
    assert_eq!(before[0]["Label"], Value::String("declared, played".to_owned()));
    assert_eq!(before[0]["Nearest"], Value::Float(f64::INFINITY));
    let before_saved = [enabled, disabled].map(|entity| saved(&game, entity, CHANGED));

    build(&game, Some(REMOVED));
    let (reload, warned) = with_diagnostics(|| crate::reload_managed_play(&mut game.app));

    let reload = reload.expect("a removed type does not end play");
    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (3, 1));
    assert!(matches!(&warned[..], [one] if one.contains(CHANGED)), "{warned:?}");
    assert_eq!(game.fields(enabled, LIVE), neighbour);
    assert_eq!(
        waiting(&game.app.world, enabled, CHANGED),
        Some((before[0].clone(), true))
    );
    assert_eq!(
        waiting(&game.app.world, disabled, CHANGED),
        Some((before[1].clone(), false))
    );
    assert_eq!(
        [enabled, disabled].map(|entity| saved(&game, entity, CHANGED)),
        before_saved
    );

    let ((), warned) = with_diagnostics(|| {
        game.run_frame();
        crate::reload_managed_play(&mut game.app).expect("the type is still gone");
        game.run_frame();
    });

    assert_eq!(warned, Vec::<String>::new(), "the same scripts wait on");
    assert_eq!(
        waiting(&game.app.world, enabled, CHANGED),
        Some((before[0].clone(), true))
    );

    build(&game, Some(OTHER_FIELDS));
    let reload = crate::reload_managed_play(&mut game.app).expect("the type is back");

    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (1, 3));
    assert_eq!(game.fields(enabled, LIVE), neighbour);
    for (entity, before) in [enabled, disabled].into_iter().zip(before) {
        assert_eq!(game.fields(entity, CHANGED), awoken(renamed_fields(before)));
        assert_eq!(waiting(&game.app.world, entity, CHANGED), None);
    }
    assert!(is_enabled(&game, enabled, CHANGED));
    assert!(!is_enabled(&game, disabled, CHANGED));
}

/// The assembly still declares the script, but its metadata lacks it, as a
/// build that stopped halfway leaves them.
#[test]
fn a_script_whose_type_is_refused_comes_back_whole() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = play();
    let enabled = game.nodes[0];
    let before = game.fields(enabled, CHANGED);

    game.scripts.install(stage_test_assembly(Some(REMOVED)).path(), |name| {
        !name.starts_with("ScriptTestAssembly.")
    });
    crate::reload_managed_play(&mut game.app).expect("a refused type does not end play");

    assert_eq!(waiting(&game.app.world, enabled, CHANGED), Some((before.clone(), true)));

    build(&game, None);
    crate::reload_managed_play(&mut game.app).expect("the type is repaired");

    assert_eq!(game.fields(enabled, CHANGED), awoken(before));
}

/// Takes the script that made a reload fail away, and plays again.
pub(super) fn play_again(game: &mut Game) {
    assert!(!crate::managed_play_is_loaded(&game.app.world));
    game.app
        .world
        .get_component_mut::<PendingScriptFields>(game.nodes[0])
        .expect("the scripts wait again")
        .remove(UNBINDABLE);
    start_managed_play(&mut game.app, game.scripts.path());
    game.run_frame();
}

pub(super) fn fail_reload(game: &mut Game) {
    author(
        &mut game.app.world,
        game.nodes[0],
        UNBINDABLE,
        "Speed",
        Value::Float(1.0),
        true,
    );
    let error = crate::reload_managed_play(&mut game.app).expect_err("one script does not bind");
    assert!(
        matches!(
            error,
            ManagedPlayError::ReloadStage(ManagedPlayReloadError::ReattachFailed { .. })
        ),
        "{error}"
    );
}

#[test]
fn a_failed_reload_leaves_every_script_its_values() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = play();
    let before = game.fields(game.nodes[0], CHANGED);

    fail_reload(&mut game);
    play_again(&mut game);

    assert_eq!(game.fields(game.nodes[0], CHANGED), awoken(before));
    assert!(!is_enabled(&game, game.nodes[1], CHANGED));
}

#[test]
fn a_reload_that_fails_after_a_type_went_puts_its_values_back_by_name() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = play();
    let [enabled, disabled] = game.nodes;
    let before = [enabled, disabled].map(|entity| game.fields(entity, CHANGED));

    build(&game, Some(REMOVED));
    fail_reload(&mut game);

    assert_eq!(
        waiting(&game.app.world, enabled, CHANGED),
        Some((before[0].clone(), true))
    );

    build(&game, Some(OTHER_FIELDS));
    play_again(&mut game);

    for (entity, before) in [enabled, disabled].into_iter().zip(before) {
        assert_eq!(game.fields(entity, CHANGED), awoken(renamed_fields(before)));
    }
    assert!(!is_enabled(&game, disabled, CHANGED));
}

/// The reference types of [`AURA`] go from the metadata with it, while the
/// script beside it goes on writing references of its own.
#[test]
fn a_script_that_waits_keeps_its_references() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = Game::play(|world, [node, _]| {
        author(world, node, WRITER, "Observed", Value::Integer(0), true);
        author(world, node, AURA, "ObservedStrength", Value::Integer(0), true);
    });
    let node = game.nodes[0];
    let mut updates = 0;
    let mut runs_on = |game: &mut Game| {
        for _ in 0..2 {
            game.run_frame();
            assert_eq!(game.fields(node, WRITER)["Observed"], Value::Integer(updates));
            updates += 1;
        }
    };
    runs_on(&mut game);
    assert_eq!(game.fields(node, AURA)["ObservedStrength"], Value::Integer(0));

    build(&game, Some(AURA_REMOVED));
    for _ in 0..2 {
        crate::reload_managed_play(&mut game.app).expect("a script takes its reference types with it");
        assert!(waiting(&game.app.world, node, AURA).is_some());
        runs_on(&mut game);
    }

    build(&game, None);
    crate::reload_managed_play(&mut game.app).expect("the script is back");

    assert_eq!(
        game.fields(node, AURA)["ObservedStrength"],
        Value::Integer(STORED_STRENGTH)
    );
    runs_on(&mut game);
}
