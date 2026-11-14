use super::*;
use alloc::vec;

fn methods() -> NativeScriptMethods {
    NativeScriptMethods::new(Arc::new(|_, _, _, _| Ok(())))
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).into()).collect()
}

#[test]
fn full_and_unshared_simple_names_resolve() {
    let mut table = methods();
    let door = ScriptTypeId::from_name("game::Door");
    table.register("game::Door", door, names(&["open", "close"]));

    for name in ["game::Door", "Door"] {
        let found = table.lookup(name, "open");
        assert_eq!(found.script_type, Some(door));
        assert!(found.has_method);
        assert!(!table.lookup(name, "lock").has_method);
    }
    assert_eq!(
        table.lookup("game::Door", "open").matched,
        ScriptMethodMatch::FullName
    );
    assert_eq!(
        table.lookup("Door", "open").matched,
        ScriptMethodMatch::SimpleName
    );
    assert_eq!(
        table.lookup("Gate", "open"),
        NativeMethodLookup {
            matched: ScriptMethodMatch::None,
            script_type: None,
            has_method: false,
        }
    );
}

#[test]
fn shared_simple_name_resolves_only_by_full_name() {
    let mut table = methods();
    table.register("a::Door", ScriptTypeId::from_name("a::Door"), vec![]);
    table.register(
        "b::Door",
        ScriptTypeId::from_name("b::Door"),
        names(&["open"]),
    );
    table.register(
        "b::Door",
        ScriptTypeId::from_name("b::Door"),
        names(&["open"]),
    );

    let shared = table.lookup("Door", "open");
    assert_eq!(shared.matched, ScriptMethodMatch::SharedSimpleName);
    assert_eq!(shared.script_type, None);
    assert!(!shared.has_method);
    assert!(table.lookup("b::Door", "open").has_method);
}

#[test]
fn reregistering_a_full_name_keeps_its_simple_name() {
    let mut table = methods();
    let door = ScriptTypeId::from_name("game::Door");
    table.register("game::Door", door, names(&["open"]));
    table.register("game::Door", door, names(&["open"]));

    assert_eq!(
        table.lookup("Door", "open").matched,
        ScriptMethodMatch::SimpleName
    );
}
