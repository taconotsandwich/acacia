use super::*;
use alloc::vec;

fn quarantine(scripts: &[(&str, &str)]) -> ScriptQuarantine {
    let mut quarantine = ScriptQuarantine::default();
    quarantine.replace(
        scripts
            .iter()
            .map(|(name, reason)| QuarantinedScript::new(*name, *reason)),
    );
    quarantine
}

#[test]
fn replace_records_every_script_with_its_reason_in_name_order() {
    let quarantine = quarantine(&[
        ("Game.Second", "layout fingerprint mismatch"),
        ("Game.First", "absent from the paired behavior manifest"),
    ]);

    assert_eq!(quarantine.len(), 2);
    assert!(quarantine.contains("Game.First"));
    assert_eq!(
        quarantine.reason("Game.Second"),
        Some("layout fingerprint mismatch")
    );
    assert_eq!(quarantine.reason("Game.Registered"), None);
    assert_eq!(
        quarantine.iter().collect::<Vec<_>>(),
        vec![
            ("Game.First", "absent from the paired behavior manifest"),
            ("Game.Second", "layout fingerprint mismatch"),
        ]
    );
}

#[test]
fn an_unchanged_quarantine_is_reported_exactly_once() {
    let mut quarantine = quarantine(&[("Game.Broken", "layout fingerprint mismatch")]);

    assert_eq!(
        quarantine.take_unreported(),
        vec![QuarantinedScript::new(
            "Game.Broken",
            "layout fingerprint mismatch"
        )]
    );
    assert!(quarantine.take_unreported().is_empty());

    quarantine.replace([QuarantinedScript::new(
        "Game.Broken",
        "layout fingerprint mismatch",
    )]);
    assert!(quarantine.take_unreported().is_empty());
}

#[test]
fn a_changed_reason_or_a_new_script_reports_again() {
    let mut quarantine = quarantine(&[("Game.Broken", "layout fingerprint mismatch")]);
    assert_eq!(quarantine.take_unreported().len(), 1);

    quarantine.replace([
        QuarantinedScript::new("Game.Broken", "type ID mismatch"),
        QuarantinedScript::new("Game.Other", "layout fingerprint mismatch"),
    ]);

    assert_eq!(
        quarantine.take_unreported(),
        vec![
            QuarantinedScript::new("Game.Broken", "type ID mismatch"),
            QuarantinedScript::new("Game.Other", "layout fingerprint mismatch"),
        ]
    );
}

#[test]
fn replace_drops_scripts_a_later_commit_accepted() {
    let mut quarantine = quarantine(&[("Game.Broken", "layout fingerprint mismatch")]);

    quarantine.replace([]);

    assert!(quarantine.is_empty());
    assert!(!quarantine.contains("Game.Broken"));
    assert!(quarantine.take_unreported().is_empty());
}
