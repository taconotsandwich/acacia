//! What may be done with a property of element state.

use crate::ids::UIPropertyId;
use crate::property::{UIPropertyAccess, UIStateProperty};

#[test]
fn each_access_allows_only_itself() {
    let each = [
        UIPropertyAccess::READ,
        UIPropertyAccess::WRITE,
        UIPropertyAccess::BIND,
        UIPropertyAccess::ANIMATE,
        UIPropertyAccess::CLEAR,
    ];
    for (granted_at, granted) in each.into_iter().enumerate() {
        assert!(!UIPropertyAccess::NONE.allows(granted), "{granted:?}");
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
    let text = UIStateProperty::find(UIPropertyId::TEXT).expect("text is element state");
    assert_eq!(text.name, "text");
    let granted = UIPropertyAccess::READ
        .with(UIPropertyAccess::WRITE)
        .with(UIPropertyAccess::BIND);
    assert!(text.access.allows(granted));
    assert!(!text.access.allows(UIPropertyAccess::ANIMATE));
    assert!(!text.access.allows(UIPropertyAccess::CLEAR));

    let stroke_width =
        UIStateProperty::find(UIPropertyId::STROKE_WIDTH).expect("stroke-width is an internal binding target");
    assert!(stroke_width.access.allows(UIPropertyAccess::BIND));
    assert!(!stroke_width.access.allows(UIPropertyAccess::WRITE));
    assert!(!stroke_width.access.allows(UIPropertyAccess::READ));
}
