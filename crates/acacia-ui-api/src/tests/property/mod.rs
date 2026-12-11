//! What may be done with a property of element state.

use crate::ids::UiPropertyId;
use crate::property::{UiPropertyAccess, UiStateProperty};

#[test]
fn each_access_allows_only_itself() {
    let each = [
        UiPropertyAccess::READ,
        UiPropertyAccess::WRITE,
        UiPropertyAccess::BIND,
        UiPropertyAccess::ANIMATE,
        UiPropertyAccess::CLEAR,
    ];
    for (granted_at, granted) in each.into_iter().enumerate() {
        assert!(!UiPropertyAccess::NONE.allows(granted), "{granted:?}");
        for (wanted_at, wanted) in each.into_iter().enumerate() {
            assert_eq!(
                granted.allows(wanted),
                granted_at == wanted_at,
                "{granted:?} {wanted:?}"
            );
        }
    }
}

#[test]
fn a_state_property_allows_what_its_row_grants_and_nothing_else() {
    let text = UiStateProperty::find(UiPropertyId::TEXT).expect("text is element state");
    assert_eq!(text.name, "text");
    let granted = UiPropertyAccess::READ
        .with(UiPropertyAccess::WRITE)
        .with(UiPropertyAccess::BIND);
    assert!(text.access.allows(granted));
    assert!(!text.access.allows(UiPropertyAccess::ANIMATE));
    assert!(!text.access.allows(UiPropertyAccess::CLEAR));

    let stroke_width =
        UiStateProperty::find(UiPropertyId::STROKE_WIDTH).expect("stroke-width is an internal binding target");
    assert!(stroke_width.access.allows(UiPropertyAccess::BIND));
    assert!(!stroke_width.access.allows(UiPropertyAccess::WRITE));
    assert!(!stroke_width.access.allows(UiPropertyAccess::READ));
}
