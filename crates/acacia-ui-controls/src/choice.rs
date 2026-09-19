//! Captures a picker's edit target for the lifetime of the native popup.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChoiceSession {
    pub active: bool,
    pub target: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceEvent {
    Open,
    Choose,
    Toggle,
    Cancel,
}

impl ChoiceSession {
    /// Returns whether opening/choosing is allowed. A toggle keeps the picker
    /// open; every other terminal event consumes its captured target.
    pub fn transition(&mut self, event: ChoiceEvent, target: &str, enabled: bool) -> bool {
        match event {
            ChoiceEvent::Open => {
                self.active = enabled;
                self.target = target.to_owned();
                enabled
            }
            ChoiceEvent::Choose | ChoiceEvent::Toggle => {
                let accepted = self.active && enabled && self.target == target;
                self.active = accepted && event == ChoiceEvent::Toggle;
                accepted
            }
            ChoiceEvent::Cancel => {
                self.active = false;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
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
}
