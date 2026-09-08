use super::*;

/// A group written as `checked`/`disabled` pairs, in document order.
fn group(members: &[(bool, bool)]) -> Vec<RadioMember> {
    members
        .iter()
        .map(|&(checked, disabled)| RadioMember { checked, disabled })
        .collect()
}

#[test]
fn a_group_that_was_never_touched_holds_nothing() {
    assert_eq!(selected(&group(&[(false, false), (false, false)])), None);
    assert_eq!(selected(&[]), None);
}

#[test]
fn a_group_written_with_several_answers_keeps_the_last_one() {
    assert_eq!(
        selected(&group(&[(true, false), (false, false), (true, false)])),
        Some(2)
    );
}

#[test]
fn pressing_a_member_takes_the_group_from_the_one_that_had_it() {
    let members = group(&[(true, false), (false, false), (false, false)]);
    assert_eq!(press(&members, 2), RadioPress::Selected(2));
}

#[test]
fn a_radio_that_is_on_stays_on_when_it_is_pressed_again() {
    let members = group(&[(true, false), (false, false)]);
    assert_eq!(
        press(&members, 0),
        RadioPress::Unchanged,
        "a radio has no second state to be pressed into"
    );
}

#[test]
fn a_member_that_refuses_input_refuses_the_press() {
    let members = group(&[(true, false), (false, true)]);
    assert_eq!(press(&members, 1), RadioPress::Unchanged);
    assert_eq!(
        selected(&members),
        Some(0),
        "and the group keeps what it held"
    );
}

#[test]
fn a_press_on_no_member_is_not_a_press_on_the_group() {
    assert_eq!(press(&group(&[(false, false)]), 7), RadioPress::Unchanged);
    assert_eq!(press(&[], 0), RadioPress::Unchanged);
}
