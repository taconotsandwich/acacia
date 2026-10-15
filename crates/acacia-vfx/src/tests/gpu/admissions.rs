use super::*;

#[test]
fn a_delayed_sample_keeps_every_later_admission_charged() {
    let mut admissions = Admissions::default();
    admissions.admit(1, 30, 10.0);
    admissions.admit(2, 20, 10.0);
    admissions.admit(3, 10, 10.0);
    admissions.reconcile(1, 5, 10.0);
    assert_eq!(admissions.count(), 35);
    admissions.reconcile(2, 0, 10.0);
    assert_eq!(admissions.count(), 10);
}

#[test]
fn no_readback_admissions_expire_only_after_device_simulation() {
    let mut admissions = Admissions::default();
    admissions.admit(1, 100, 1.0);
    admissions.advance(1, 10.0);
    assert_eq!(
        admissions.count(),
        100,
        "birth may be the frame's last step"
    );
    admissions.advance(2, 0.5);
    admissions.advance(3, 0.0);
    assert_eq!(
        admissions.count(),
        100,
        "paused time cannot release the budget"
    );
    admissions.advance(4, 0.5);
    assert_eq!(admissions.count(), 0);
}

#[test]
fn batches_keep_the_longest_lifetime_and_clear_releases_everything() {
    let mut admissions = Admissions::default();
    admissions.admit(1, 5, 0.1);
    admissions.admit(1, 2, 2.0);
    admissions.advance(2, 1.0);
    assert_eq!(admissions.count(), 7);
    admissions.clear();
    assert_eq!(admissions.count(), 0);
}

#[test]
fn cancelling_an_unsubmitted_plan_keeps_earlier_device_admissions() {
    let mut admissions = Admissions::default();
    admissions.admit(1, 5, 1.0);
    admissions.admit(2, 7, 1.0);
    admissions.cancel(2);
    assert_eq!(admissions.count(), 5);
}
