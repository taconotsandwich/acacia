use super::*;

#[test]
fn a_choice_is_consumed_once_and_never_retargets() {
    let mut session = ChoiceSession::default();
    assert!(!session.transition(ChoiceEvent::Choose, "a", true));
    assert!(session.transition(ChoiceEvent::Open, "a", true));
    assert!(!session.transition(ChoiceEvent::Choose, "b", true));
    assert!(!session.transition(ChoiceEvent::Choose, "a", true));
    session.transition(ChoiceEvent::Open, "a", true);
    assert!(session.transition(ChoiceEvent::Choose, "a", true));
    assert!(!session.transition(ChoiceEvent::Choose, "a", true));
}

#[test]
fn toggles_keep_the_target_until_cancel_disable_or_replacement() {
    let mut session = ChoiceSession::default();
    session.transition(ChoiceEvent::Open, "a", true);
    assert!(session.transition(ChoiceEvent::Toggle, "a", true));
    assert!(session.transition(ChoiceEvent::Toggle, "a", true));
    session.transition(ChoiceEvent::Cancel, "a", true);
    assert!(!session.transition(ChoiceEvent::Toggle, "a", true));
    session.transition(ChoiceEvent::Open, "a", true);
    assert!(!session.transition(ChoiceEvent::Toggle, "a", false));
    assert!(!session.transition(ChoiceEvent::Open, "a", false));
}
