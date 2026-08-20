use super::*;

#[test]
fn intern_returns_same_id_for_same_string() {
    let mut interner = ControlPathInterner::new();
    let id1 = interner.intern("gamepad/button/south");
    let id2 = interner.intern("gamepad/button/south");
    assert_eq!(id1, id2);
}

#[test]
fn intern_returns_different_ids_for_different_strings() {
    let mut interner = ControlPathInterner::new();
    let id1 = interner.intern("gamepad/button/south");
    let id2 = interner.intern("gamepad/button/north");
    assert_ne!(id1, id2);
}

#[test]
fn resolve_returns_correct_string() {
    let mut interner = ControlPathInterner::new();
    let id = interner.intern("keyboard/key/space");
    assert_eq!(interner.resolve(id), Some("keyboard/key/space"));
}

#[test]
fn lookup_returns_correct_id() {
    let mut interner = ControlPathInterner::new();
    let id = interner.intern("mouse/button/left");
    assert_eq!(interner.lookup("mouse/button/left"), Some(id));
}

#[test]
fn lookup_returns_none_for_unknown_string() {
    let interner = ControlPathInterner::new();
    assert_eq!(interner.lookup("does/not/exist"), None);
}

#[test]
fn len_tracks_unique_entries() {
    let mut interner = ControlPathInterner::new();
    assert_eq!(interner.len(), 0);
    interner.intern("a");
    assert_eq!(interner.len(), 1);
    interner.intern("b");
    assert_eq!(interner.len(), 2);
    interner.intern("a");
    assert_eq!(interner.len(), 2);
}
