use super::{former_name_in_use, same_name, stores_key};
use crate::references::Implementation;

const fn implementation(
    name: &'static str,
    former_names: &'static [&'static str],
) -> Implementation {
    Implementation {
        name,
        simple_name: crate::codec::simple_name(name),
        former_names,
    }
}

#[test]
fn names_compare_as_text() {
    assert!(same_name("Dash", "Dash"));
    assert!(!same_name("Dash", "Dasher"));
    assert!(!same_name("Dash", "dash"));
    assert!(stores_key(&["label", "type"], "type"));
    assert!(!stores_key(&["label"], "type"));
}

#[test]
fn an_old_short_name_names_one_implementation() {
    let distinct = [
        implementation("Game.Dash", &["Old.Blink"]),
        implementation("Game.Chain", &["Old.Link", "Game.Chain"]),
    ];
    assert!(!former_name_in_use(&distinct, 0));
    assert!(!former_name_in_use(&distinct, 1));
    let current = [
        implementation("Game.Dash", &[]),
        implementation("Game.Chain", &["Older.Dash"]),
    ];
    assert!(former_name_in_use(&current, 1));
    let claimed = [
        implementation("Game.Dash", &["Old.Blink"]),
        implementation("Game.Chain", &["Other.Blink"]),
    ];
    assert!(former_name_in_use(&claimed, 0));
    assert!(former_name_in_use(&claimed, 1));
}
