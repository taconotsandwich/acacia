//! The blackboard's typed keys.

use crate::script::{Blackboard, BlackboardKey};

const TARGET: BlackboardKey<u32> = BlackboardKey::new("target");
const TARGET_NAME: BlackboardKey<String> = BlackboardKey::new("target");
const TIMER: BlackboardKey<f32> = BlackboardKey::new("timer");

#[test]
fn an_entry_reads_back_only_through_a_key_of_its_type() {
    let mut blackboard = Blackboard::default();
    blackboard.set(TARGET, 7);

    assert_eq!(blackboard.get(TARGET), Some(&7));
    assert_eq!(blackboard.get(TARGET_NAME), None);
    assert!(blackboard.has(TARGET_NAME));
    assert_eq!(blackboard.get_or_default(TARGET_NAME, "none".to_string()), "none");
    assert_eq!(blackboard.len(), 1);
    assert_eq!(TARGET.name(), "target");
}

#[test]
fn setting_a_name_again_replaces_the_entry_whatever_its_type() {
    let mut blackboard = Blackboard::default();
    blackboard.set(TARGET, 7);
    blackboard.set(TARGET_NAME, "gate".to_string());

    assert_eq!(blackboard.get(TARGET), None);
    assert_eq!(blackboard.get(TARGET_NAME).map(String::as_str), Some("gate"));
    assert_eq!(blackboard.len(), 1);
}

#[test]
fn entries_change_in_place_and_go_on_remove_and_clear() {
    let mut blackboard = Blackboard::default();
    blackboard.set(TIMER, 1.0);
    *blackboard.get_mut(TIMER).expect("the timer is stored") += 0.5;
    assert_eq!(blackboard.get_or_default(TIMER, 0.0), 1.5);

    assert!(blackboard.remove(TIMER));
    assert!(!blackboard.remove(TIMER));
    assert!(!blackboard.has(TIMER));

    blackboard.set(TARGET, 3);
    blackboard.set(TIMER, 2.0);
    blackboard.clear();
    assert!(blackboard.is_empty());
}

#[test]
fn a_key_may_take_its_name_from_data() {
    let mut blackboard = Blackboard::default();
    {
        let authored = format!("tar{}", "get");
        blackboard.set(BlackboardKey::new(&authored), 9_u32);
    }

    assert_eq!(blackboard.get(TARGET), Some(&9));
}

#[test]
#[should_panic(expected = "a blackboard key needs a name")]
fn a_key_needs_a_name() {
    BlackboardKey::<u32>::new("   ");
}
