use super::UNDOABLE;
use crate::routes::route_spec;

#[test]
fn every_undoable_route_rolls_back() {
    crate::initialize_editor_registry();
    for api in UNDOABLE {
        let spec = route_spec(api).unwrap_or_else(|| panic!("{api} names no route"));
        assert!(spec.rolls_back(), "{api}");
    }
}
