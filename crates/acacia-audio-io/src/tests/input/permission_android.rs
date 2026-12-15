use super::*;

#[test]
fn rules_refuse_after_permanent_denial_when_no_rationale_is_shown() {
    let mut rules = Rules::default();
    assert_eq!(rules.state(), AudioInputPermission::Undetermined);
    assert_eq!(rules.decide(false), RequestAction::Ask);

    rules.asked();
    assert_eq!(rules.state(), AudioInputPermission::Pending);
    assert_eq!(
        rules.observe(Observation {
            granted: false,
            focused: false,
        }),
        AudioInputPermission::Pending
    );
    assert_eq!(
        rules.observe(Observation {
            granted: false,
            focused: true,
        }),
        AudioInputPermission::Denied
    );

    assert_eq!(rules.decide(false), RequestAction::Refuse);
    assert_eq!(rules.decide(true), RequestAction::Ask);

    let mut refused = Rules::default();
    refused.asked();
    refused.refused();
    assert_eq!(refused.state(), AudioInputPermission::Denied);
    assert_eq!(refused.decide(false), RequestAction::Refuse);
}

#[test]
fn pending_decide_refuses_only_silent_unfocused_requests() {
    let mut rules = Rules::default();
    rules.asked();
    assert_eq!(rules.state(), AudioInputPermission::Pending);
    assert_eq!(rules.decide(true), RequestAction::Nothing);
    assert_eq!(rules.decide(false), RequestAction::Refuse);

    assert_eq!(
        rules.observe(Observation {
            granted: false,
            focused: false,
        }),
        AudioInputPermission::Pending
    );
    assert_eq!(rules.decide(false), RequestAction::Nothing);
}
