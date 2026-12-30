//! Reloading a live script whose fields were added, removed or retyped keeps
//! every convertible value and falls back to the initializer with one warning
//! per script type and field for the rest.

use super::reload_edits::Game;
use super::reload_removed_types::{
    AURA, CHANGED, OTHER_FIELDS, REMOVED, awoken, build, fail_reload, is_enabled, play_again, waiting,
};
use super::waiting_scripts::{LIVE, author, with_diagnostics};
use acacia_binary::Value;

use crate::managed_scripts::test_support::enter_managed_play_test;
use crate::{ManagedPlayError, ManagedPlayReloadError};

const PROBE: &str = "ScriptTestAssembly.ConversionProbeScript";
const OTHER_TYPES: &str = "CHANGED_SCRIPT_TYPES";
const GLOW_CHANGED: &str = "GLOW_LAYOUT_CHANGED";

fn play_changed() -> Game {
    let mut game = Game::play(|world, [enabled, disabled]| {
        author(world, enabled, LIVE, "Speed", Value::Float(7.5), true);
        author(world, enabled, CHANGED, "Speed", Value::Float(2.5), true);
        author(world, disabled, CHANGED, "Speed", Value::Float(3.5), false);
    });
    game.run_frame();
    game
}

fn assert_fallback_warning(warned: &[String], script: &str, field: &str, from_type: &str, to_type: &str) {
    let matches: Vec<_> = warned
        .iter()
        .filter(|msg| msg.contains(script) && msg.contains(field))
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "expected one warning for {script}.{field}, got {matches:?} in {warned:?}"
    );
    let msg = matches[0];
    assert!(
        msg.contains(from_type) && msg.contains(to_type),
        "warning for {script}.{field} must name both {from_type} and {to_type}: {msg}"
    );
}

#[test]
fn a_live_script_reloads_when_fields_are_added_removed_and_retyped() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = play_changed();
    let [enabled, disabled] = game.nodes;
    let neighbour = game.fields(enabled, LIVE);
    let before = [enabled, disabled].map(|entity| game.fields(entity, CHANGED));

    build(&game, Some(OTHER_FIELDS));
    let (reload, warned) = with_diagnostics(|| crate::reload_managed_play(&mut game.app));

    let reload = reload.expect("adding and removing fields does not end play");
    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (3, 3));
    assert_eq!(warned, Vec::<String>::new());
    assert_eq!(game.fields(enabled, LIVE), neighbour);
    for (entity, mut expected) in [enabled, disabled].into_iter().zip(before) {
        expected.remove("Speed");
        expected.insert("Armor".to_owned(), Value::Integer(12));
        assert_eq!(game.fields(entity, CHANGED), awoken(expected));
    }
    assert!(is_enabled(&game, enabled, CHANGED));
    assert!(!is_enabled(&game, disabled, CHANGED));

    build(&game, Some(OTHER_TYPES));
    let (reload, warned) = with_diagnostics(|| crate::reload_managed_play(&mut game.app));

    let reload = reload.expect("retyping fields does not end play");
    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (3, 3));
    assert_eq!(game.fields(enabled, LIVE), neighbour);
    assert_eq!(warned.len(), 2, "one warning per script type and field: {warned:?}");
    assert_fallback_warning(&warned, CHANGED, "Label", "string", "int");
    assert_fallback_warning(&warned, CHANGED, "Nearest", "float", "int");
    for entity in [enabled, disabled] {
        let fields = game.fields(entity, CHANGED);
        assert_eq!(fields["Health"], Value::Float(10.0));
        assert_eq!(fields["Label"], Value::Integer(99));
        assert_eq!(fields["Nearest"], Value::Integer(77));
        assert_eq!(fields["Armor"], Value::Integer(12));
        assert_eq!(fields["AwakeCount"], Value::Integer(3));
        assert!(!fields.contains_key("Speed"));
    }
    assert!(is_enabled(&game, enabled, CHANGED));
    assert!(!is_enabled(&game, disabled, CHANGED));
}

#[test]
fn live_field_conversions_keep_convertible_values_and_warn_once_per_fallback() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = Game::play(|world, [enabled, disabled]| {
        author(world, enabled, LIVE, "Speed", Value::Float(7.5), true);
        author(world, enabled, PROBE, "Removed", Value::Integer(7), true);
        author(world, disabled, PROBE, "Removed", Value::Integer(7), false);
    });
    game.run_frame();
    let [enabled, disabled] = game.nodes;
    let neighbour = game.fields(enabled, LIVE);

    build(&game, Some(OTHER_TYPES));
    let (reload, warned) = with_diagnostics(|| crate::reload_managed_play(&mut game.app));

    let reload = reload.expect("retyped fields and reference field edits reload cleanly");
    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (3, 3));
    assert_eq!(game.fields(enabled, LIVE), neighbour);

    let expected_warnings = [
        ("OverflowDouble", "double", "float"),
        ("OverflowInt", "int", "short"),
        ("NanToInt", "float", "int"),
        ("InfToInt", "float", "int"),
        ("UuidToNodeRef", "string", "NodeRef"),
        ("NodeRefToString", "NodeRef", "string"),
        ("UuidToAssetRef", "string", "AssetRef"),
        ("AssetRefToString", "AssetRef", "string"),
        ("NodeRefToAssetRef", "NodeRef", "AssetRef"),
        ("AssetRefToNodeRef", "AssetRef", "NodeRef"),
        ("IntToRef", "int", "[Reference]"),
        ("RefToInt", "[Reference]", "int"),
        ("FailingList", "List<int>", "List<short>"),
        ("FailingStructList[].Score", "int", "string"),
    ];
    assert_eq!(
        warned.len(),
        expected_warnings.len(),
        "expected one warning per failing field across both entities: {warned:?}"
    );
    for (field, from_type, to_type) in expected_warnings {
        assert_fallback_warning(&warned, PROBE, field, from_type, to_type);
    }

    for entity in [enabled, disabled] {
        let fields = game.fields(entity, PROBE);
        assert!(!fields.contains_key("Removed"));
        assert!(!fields.contains_key("RemovedRef"));
        assert_eq!(fields["Added"], Value::Integer(42));
        assert_eq!(fields["AwakeCount"], Value::Integer(2));
        assert_eq!(fields["RoundedDouble"], acacia_binary::f32_to_value(0.1f64 as f32));
        assert_eq!(fields["RoundedInt"], acacia_binary::f32_to_value(16_777_217i32 as f32));
        assert_eq!(fields["OverflowDouble"], acacia_binary::f32_to_value(3.25f32));
        assert_eq!(fields["OverflowInt"], Value::Integer(17));
        assert_eq!(fields["NanToInt"], Value::Integer(23));
        assert_eq!(fields["InfToInt"], Value::Integer(29));
        assert_eq!(
            fields["AssetSwap"],
            Value::String("01020304-0506-0708-090a-0b0c0d0e0f10".to_owned())
        );
        assert_eq!(fields["UuidToNodeRef"], Value::String(String::new()));
        assert_eq!(fields["NodeRefToString"], Value::String("node-fallback".to_owned()));
        assert_eq!(fields["UuidToAssetRef"], Value::String(String::new()));
        assert_eq!(fields["AssetRefToString"], Value::String("asset-fallback".to_owned()));
        assert_eq!(fields["NodeRefToAssetRef"], Value::String(String::new()));
        assert_eq!(fields["AssetRefToNodeRef"], Value::String(String::new()));
        assert_eq!(fields["IntToRef"], Value::Integer(0));
        assert_eq!(fields["RefToInt"], Value::Integer(31));
        assert_eq!(fields["ObservedKeptStrength"], Value::Integer(8));
        assert_eq!(fields["ObservedAddedStacks"], Value::Integer(6));
        assert_eq!(
            fields["FailingList"],
            Value::Array(vec![Value::Integer(5), Value::Integer(6)])
        );
        assert_eq!(
            fields["ConvertingList"],
            Value::Array(vec![
                acacia_binary::f32_to_value(10.0),
                acacia_binary::f32_to_value(20.0),
            ])
        );
        assert_eq!(
            fields["EvolvingStructList"],
            Value::Array(vec![Value::Table(acacia_binary::Table::from([
                ("Name".to_owned(), Value::String("Sword".to_owned())),
                ("Count".to_owned(), acacia_binary::f32_to_value(3.0)),
                ("Bonus".to_owned(), acacia_binary::f32_to_value(0.0)),
            ]))])
        );
        assert_eq!(
            fields["EvolvingStructMap"],
            Value::Array(vec![Value::Table(acacia_binary::Table::from([
                ("Key".to_owned(), Value::String("main".to_owned())),
                (
                    "Value".to_owned(),
                    Value::Table(acacia_binary::Table::from([
                        ("Name".to_owned(), Value::String("Shield".to_owned())),
                        ("Count".to_owned(), acacia_binary::f32_to_value(5.0)),
                        ("Bonus".to_owned(), acacia_binary::f32_to_value(0.0)),
                    ]))
                ),
            ]))])
        );
        assert_eq!(
            fields["FailingStructList"],
            Value::Array(vec![Value::Table(acacia_binary::Table::from([
                ("Name".to_owned(), Value::String("fallback".to_owned())),
                ("Score".to_owned(), Value::String("zero".to_owned())),
            ]))])
        );
    }
    assert!(is_enabled(&game, enabled, PROBE));
    assert!(!is_enabled(&game, disabled, PROBE));
    game.run_frame();
}

#[test]
fn a_waiting_script_returns_with_retyped_fields() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = play_changed();
    let [enabled, disabled] = game.nodes;

    build(&game, Some(REMOVED));
    crate::reload_managed_play(&mut game.app).expect("removed type waits");
    assert!(waiting(&game.app.world, enabled, CHANGED).is_some());
    game.run_frame();
    crate::reload_managed_play(&mut game.app).expect("still waiting through another reload");

    build(&game, Some(OTHER_TYPES));
    let (reload, warned) = with_diagnostics(|| crate::reload_managed_play(&mut game.app));

    let reload = reload.expect("waiting script returns with retyped fields");
    assert_eq!((reload.detached_scripts, reload.reattached_scripts), (1, 3));
    assert_eq!(warned.len(), 2, "{warned:?}");
    assert_fallback_warning(&warned, CHANGED, "Label", "string", "int");
    assert_fallback_warning(&warned, CHANGED, "Nearest", "float", "int");
    for entity in [enabled, disabled] {
        let fields = game.fields(entity, CHANGED);
        assert_eq!(fields["Health"], Value::Float(10.0));
        assert_eq!(fields["Label"], Value::Integer(99));
        assert_eq!(fields["Nearest"], Value::Integer(77));
        assert_eq!(fields["Armor"], Value::Integer(12));
        assert_eq!(fields["AwakeCount"], Value::Integer(2));
        assert_eq!(waiting(&game.app.world, entity, CHANGED), None);
    }
    assert!(is_enabled(&game, enabled, CHANGED));
    assert!(!is_enabled(&game, disabled, CHANGED));
}

#[test]
fn a_reload_that_fails_recovers_into_retyped_fields() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = play_changed();
    let [enabled, disabled] = game.nodes;

    fail_reload(&mut game);

    build(&game, Some(OTHER_TYPES));
    let ((), warned) = with_diagnostics(|| play_again(&mut game));

    assert_eq!(warned.len(), 2, "{warned:?}");
    assert_fallback_warning(&warned, CHANGED, "Label", "string", "int");
    assert_fallback_warning(&warned, CHANGED, "Nearest", "float", "int");
    for entity in [enabled, disabled] {
        let fields = game.fields(entity, CHANGED);
        assert_eq!(fields["Health"], Value::Float(10.0));
        assert_eq!(fields["Label"], Value::Integer(99));
        assert_eq!(fields["Nearest"], Value::Integer(77));
        assert_eq!(fields["Armor"], Value::Integer(12));
        assert_eq!(fields["AwakeCount"], Value::Integer(2));
    }
    assert!(is_enabled(&game, enabled, CHANGED));
    assert!(!is_enabled(&game, disabled, CHANGED));
}

#[test]
fn a_changed_reference_type_layout_still_refuses_reload_naming_the_type() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = Game::play(|world, [node, _]| {
        author(world, node, AURA, "ObservedStrength", Value::Integer(0), true);
    });
    game.run_frame();

    build(&game, Some(GLOW_CHANGED));
    let error = crate::reload_managed_play(&mut game.app).expect_err("changed reference layout is refused");

    assert!(
        matches!(
            error,
            ManagedPlayError::ReloadStage(ManagedPlayReloadError::CompleteFailed(_))
        ),
        "{error}"
    );
    let detail = error.to_string();
    assert!(
        detail.contains("ScriptTestAssembly.Glow"),
        "refusal must name the changed reference type: {detail}"
    );
}
