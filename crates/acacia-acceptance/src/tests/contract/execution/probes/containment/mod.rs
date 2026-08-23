use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;

struct FakeControl {
    fail_on: Option<&'static str>,
    calls: Rc<RefCell<Vec<&'static str>>>,
    owner_validations: usize,
}

impl FakeControl {
    fn step(&mut self, stage: &'static str) -> Result<(), String> {
        self.calls.borrow_mut().push(stage);
        if self.fail_on == Some(stage) {
            Err(format!("{stage} control failure"))
        } else {
            Ok(())
        }
    }
}

impl ContainmentControl for FakeControl {
    fn validate_owner(
        &mut self,
        _facts: &CompleteDescendantContainmentFacts,
    ) -> Result<(), String> {
        self.owner_validations += 1;
        let stage = if self.owner_validations == 1 {
            "owner-validation"
        } else {
            "post-drain-owner-validation"
        };
        self.step(stage)
    }

    fn attach(&mut self) -> Result<(), String> {
        self.step("attach")
    }

    fn terminate(&mut self) -> Result<(), String> {
        self.step("terminate")
    }

    fn reap(&mut self) -> Result<(), String> {
        self.step("reap")
    }

    fn drain(&mut self) -> Result<(), String> {
        self.step("drain")
    }
}

fn fake_control(
    fail_on: Option<&'static str>,
    calls: Rc<RefCell<Vec<&'static str>>>,
) -> FakeControl {
    FakeControl {
        fail_on,
        calls,
        owner_validations: 0,
    }
}

#[test]
fn unix_process_group_runs_the_control_cycle_and_is_available() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let result = complete_descendant_containment_probe(
        Some(ProcessContainmentGuarantee::ProcessGroupOnly),
        ProcessContainmentBackend::UnixProcessGroup,
        || fake_control(None, Rc::clone(&calls)),
    );

    let ContainmentProbeResult::Available { facts } = result else {
        panic!("Unix process-group containment must be available");
    };
    assert_eq!(
        facts.expected(),
        ProcessContainmentGuarantee::ProcessGroupOnly
    );
    assert_eq!(
        facts.observed(),
        Some(ProcessContainmentGuarantee::ProcessGroupOnly)
    );
    assert_eq!(facts.backend(), ProcessContainmentBackend::UnixProcessGroup);
    assert_eq!(
        facts.owner_identity(),
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID
    );
    assert_eq!(
        calls.borrow().as_slice(),
        [
            "owner-validation",
            "attach",
            "terminate",
            "reap",
            "drain",
            "post-drain-owner-validation",
        ]
    );
}

#[test]
fn unsupported_host_is_typed_unavailable_without_starting_the_control_child() {
    let constructed = Cell::new(false);
    let result =
        complete_descendant_containment_probe(None, ProcessContainmentBackend::Unsupported, || {
            constructed.set(true);
            fake_control(None, Rc::new(RefCell::new(Vec::new())))
        });

    let ContainmentProbeResult::InsufficientGuarantee { facts } = result else {
        panic!("unsupported containment must be insufficient");
    };
    assert_eq!(
        facts.expected(),
        ProcessContainmentGuarantee::CompleteDescendantTree
    );
    assert_eq!(facts.observed(), None);
    assert_eq!(facts.backend(), ProcessContainmentBackend::Unsupported);
    assert!(!constructed.get());
}

#[test]
fn claimed_backend_fails_closed_at_every_owner_stage() {
    for stage in [
        "owner-validation",
        "attach",
        "terminate",
        "reap",
        "drain",
        "post-drain-owner-validation",
    ] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let result = complete_descendant_containment_probe(
            Some(ProcessContainmentGuarantee::CompleteDescendantTree),
            ProcessContainmentBackend::WindowsJobObject,
            || fake_control(Some(stage), Rc::clone(&calls)),
        );

        let ContainmentProbeResult::Failed { reason } = result else {
            panic!("claimed `{stage}` failure must fail the probe");
        };
        assert!(reason.contains(stage), "{reason}");
        assert_eq!(calls.borrow().last(), Some(&stage));
    }
}

#[test]
fn complete_control_requires_attach_terminate_reap_drain_and_post_validation() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let result = complete_descendant_containment_probe(
        Some(ProcessContainmentGuarantee::CompleteDescendantTree),
        ProcessContainmentBackend::WindowsJobObject,
        || fake_control(None, Rc::clone(&calls)),
    );

    assert!(matches!(result, ContainmentProbeResult::Available { .. }));
    assert_eq!(
        calls.borrow().as_slice(),
        [
            "owner-validation",
            "attach",
            "terminate",
            "reap",
            "drain",
            "post-drain-owner-validation",
        ]
    );
}

#[test]
fn inconsistent_complete_backend_claim_fails_before_control_construction() {
    let constructed = Cell::new(false);
    let result = complete_descendant_containment_probe(
        Some(ProcessContainmentGuarantee::CompleteDescendantTree),
        ProcessContainmentBackend::Unsupported,
        || {
            constructed.set(true);
            fake_control(None, Rc::new(RefCell::new(Vec::new())))
        },
    );

    let ContainmentProbeResult::Failed { reason } = result else {
        panic!("inconsistent backend must fail");
    };
    assert!(reason.contains("internally inconsistent"), "{reason}");
    assert!(!constructed.get());
}
