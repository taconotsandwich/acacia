use crate::{BehaviorClock, BehaviorGraph, ExitCause, PausePolicy, VmError};

use super::driver::{Driver, delayed_graph, sequence_graph};

use BehaviorClock::{Fixed, Frame, Manual};

fn clocked(
    bytes: Vec<u8>,
    clock: BehaviorClock,
    tick_interval: u32,
    tick_phase: u32,
    pause_policy: PausePolicy,
) -> Driver {
    let mut driver = Driver::new(bytes);
    driver
        .vm
        .configure_clock(clock, tick_interval, tick_phase, pause_policy)
        .expect("valid clock");
    driver
}

fn frame_driven() -> Driver {
    clocked(sequence_graph(), Frame, 1, 0, PausePolicy::Freeze)
}

#[test]
fn a_manual_execution_refuses_automatic_ticks_and_counts_them() {
    let mut driver = Driver::new(sequence_graph());
    assert_eq!(driver.vm.clock(), Manual);

    assert_eq!(
        driver.vm.begin_step(Frame, 1, 0.25),
        Err(VmError::WrongClock {
            owner: Manual,
            ticked_by: Frame
        })
    );
    assert_eq!(
        driver.vm.begin_step(Manual, 1, 0.25),
        Err(VmError::WrongClock {
            owner: Manual,
            ticked_by: Manual
        })
    );
    assert_eq!(driver.vm.rejected_ticks(), 2);
    assert!(driver.trace.is_empty());

    driver.tick();
    driver.tick();
    assert_eq!(driver.take_trace(), ["task:First", "task:First"]);
}

#[test]
fn an_automatic_execution_refuses_every_other_source_without_evaluating() {
    let mut driver = frame_driven();

    assert_eq!(
        driver.vm.begin_tick(0.25),
        Err(VmError::WrongClock {
            owner: Frame,
            ticked_by: Manual
        })
    );
    assert_eq!(
        driver.vm.begin_step(Fixed, 1, 0.25),
        Err(VmError::WrongClock {
            owner: Frame,
            ticked_by: Fixed
        })
    );
    assert_eq!(driver.vm.rejected_ticks(), 2);
    assert!(driver.trace.is_empty());

    driver.step(Frame, 1, 0.25);
    assert_eq!(driver.take_trace(), ["task:First"]);
    assert_eq!(driver.task_deltas, [0.25], "a refused tick must not bank time");
}

#[test]
fn one_step_advances_an_execution_at_most_once() {
    let mut driver = frame_driven();
    driver.step(Frame, 5, 0.25);
    driver.take_trace();

    assert_eq!(
        driver.vm.begin_step(Frame, 5, 0.25),
        Err(VmError::AlreadyStepped { step: 5 })
    );
    assert_eq!(
        driver.vm.begin_step(Frame, 4, 0.25),
        Err(VmError::AlreadyStepped { step: 4 })
    );
    assert_eq!(driver.vm.rejected_ticks(), 2);
    assert!(driver.trace.is_empty());

    driver.step(Frame, 6, 0.25);
    assert_eq!(driver.take_trace(), ["task:First"]);
}

#[test]
fn a_lower_tick_rate_evaluates_on_its_phase_with_the_time_it_skipped() {
    let evaluated_steps = |phase| {
        let mut driver = clocked(sequence_graph(), Frame, 4, phase, PausePolicy::Freeze);
        let mut steps = Vec::new();
        for step in 0..12 {
            driver.step(Frame, step, 0.25);
            if !driver.take_trace().is_empty() {
                steps.push(step);
            }
        }
        assert_eq!(driver.vm.evaluation_delta(), 0.0);
        (steps, driver.task_deltas)
    };

    let (steps, deltas) = evaluated_steps(1);
    assert_eq!(steps, [3, 7, 11]);
    assert_eq!(deltas, [1.0, 1.0, 1.0]);
    assert_eq!(evaluated_steps(0).0, [0, 4, 8], "another phase lands on other steps");
}

#[test]
fn a_lower_tick_rate_keeps_timers_on_wall_time() {
    let mut driver = clocked(delayed_graph(), Frame, 4, 1, PausePolicy::Freeze);
    for step in 0..8 {
        driver.step(Frame, step, 0.25);
    }
    assert_eq!(driver.take_trace(), ["state:0", "state:1"]);
}

#[test]
fn the_pause_policy_decides_what_paused_time_is_worth() {
    let after_pause = |policy| {
        let mut driver = clocked(delayed_graph(), Frame, 1, 0, policy);
        driver.step(Frame, 0, 0.25);
        driver.vm.pause().expect("pause");
        for step in 1..5 {
            driver.step(Frame, step, 0.25);
        }
        assert_eq!(driver.take_trace(), ["state:0"], "a paused execution evaluates nothing");
        assert_eq!(
            driver.vm.begin_step(Frame, 4, 0.25),
            Err(VmError::AlreadyStepped { step: 4 }),
            "the step guard still applies while paused"
        );
        driver.vm.resume().expect("resume");
        driver.step(Frame, 5, 0.25);
        driver.take_trace()
    };

    assert!(after_pause(PausePolicy::Freeze).is_empty());
    assert_eq!(after_pause(PausePolicy::CatchUp), ["state:1"]);
}

#[test]
fn restart_and_replacement_keep_the_clock_but_not_its_banked_time() {
    let mut driver = clocked(sequence_graph(), Frame, 4, 1, PausePolicy::CatchUp);
    driver.step(Frame, 0, 0.25);
    driver.step(Frame, 1, 0.25);

    driver.reset();
    assert_eq!(
        driver.vm.begin_step(Frame, 1, 0.25),
        Err(VmError::AlreadyStepped { step: 1 }),
        "a restart cannot be used to advance one step twice"
    );
    driver.step(Frame, 2, 0.25);
    driver.step(Frame, 3, 0.25);
    assert_eq!(driver.task_deltas, [0.5]);

    driver.step(Frame, 4, 0.25);
    let replacement = BehaviorGraph::from_runtime_bytes(&sequence_graph()).expect("replacement");
    let first = driver.vm.begin_swap(replacement, false).expect("swap");
    driver.pump(first);
    assert_eq!(driver.vm.clock(), Frame);
    assert_eq!(driver.vm.tick_interval(), 4);
    assert_eq!(driver.vm.tick_phase(), 1);
    assert_eq!(driver.vm.pause_policy(), PausePolicy::CatchUp);
    assert_eq!(
        driver.vm.begin_step(Frame, 4, 0.25),
        Err(VmError::AlreadyStepped { step: 4 })
    );
    for step in 5..8 {
        driver.step(Frame, step, 0.25);
    }
    assert_eq!(driver.task_deltas, [0.5, 0.75]);
}

#[test]
fn clock_configuration_refuses_impossible_rates_and_a_running_operation() {
    let mut driver = Driver::new(sequence_graph());
    for (clock, tick_interval, tick_phase) in [(Frame, 0, 0), (Frame, 4, 4), (Manual, 2, 0)] {
        assert_eq!(
            driver
                .vm
                .configure_clock(clock, tick_interval, tick_phase, PausePolicy::Freeze),
            Err(VmError::InvalidTickRate {
                clock,
                tick_interval,
                tick_phase
            })
        );
    }
    assert_eq!(driver.vm.clock(), Manual);

    driver.vm.begin_tick(0.25).expect("suspended on a leaf");
    assert_eq!(
        driver.vm.configure_clock(Frame, 1, 0, PausePolicy::Freeze),
        Err(VmError::Busy)
    );
    driver.vm.cancel_operation().expect("cancel");
}

#[test]
fn only_changing_the_clock_clears_its_step_guard_and_banked_time() {
    let mut driver = clocked(sequence_graph(), Frame, 2, 0, PausePolicy::Freeze);
    driver.step(Frame, 4, 0.25);
    driver.step(Frame, 5, 0.25);

    driver
        .vm
        .configure_clock(Frame, 3, 1, PausePolicy::Freeze)
        .expect("slower rate");
    assert_eq!(
        driver.vm.begin_step(Frame, 5, 0.25),
        Err(VmError::AlreadyStepped { step: 5 })
    );
    driver.step(Frame, 8, 0.25);
    assert_eq!(driver.task_deltas, [0.25, 0.5]);

    driver.step(Frame, 9, 0.25);
    driver
        .vm
        .configure_clock(Fixed, 1, 0, PausePolicy::Freeze)
        .expect("another clock");
    driver.step(Fixed, 1, 0.25);
    assert_eq!(
        driver.task_deltas,
        [0.25, 0.5, 0.25],
        "another clock has its own counter and owes nothing from the last one"
    );
}

#[test]
fn a_stopped_execution_is_not_a_refused_tick() {
    let mut driver = frame_driven();
    driver.step(Frame, 0, 0.25);
    driver.stop(ExitCause::Cancelled);

    assert_eq!(driver.vm.begin_step(Frame, 1, 0.25), Err(VmError::NotActive));
    assert_eq!(driver.vm.rejected_ticks(), 0);
}

#[test]
fn accumulated_step_delta_overflowing_to_infinity_returns_invalid_delta_time() {
    let mut driver = clocked(delayed_graph(), Frame, 2, 0, PausePolicy::Freeze);
    assert_eq!(
        driver.vm.begin_step(Frame, 1, f32::MAX),
        Ok(crate::VmYield::Complete(crate::LayerStatus::Running))
    );
    assert_eq!(driver.vm.begin_step(Frame, 2, f32::MAX), Err(VmError::InvalidDeltaTime));
}
