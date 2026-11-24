use super::Instructions;
use criterion::measurement::Measurement;
use std::panic::{UnwindSafe, catch_unwind};

fn panic_message(measure: impl FnOnce() + UnwindSafe) -> String {
    let payload = catch_unwind(measure).expect_err("the measurement must fail");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .expect("the panic carries a message")
}

#[cfg(not(all(target_os = "linux", feature = "callgrind")))]
#[test]
fn start_without_the_shim_names_the_callgrind_feature() {
    assert_eq!(
        panic_message(|| Instructions.start()),
        super::callgrind::MISSING
    );
}

#[cfg(not(all(target_os = "linux", feature = "callgrind")))]
#[test]
fn end_without_the_shim_fails_instead_of_reporting_zero() {
    assert_eq!(
        panic_message(|| {
            Instructions.end(());
        }),
        super::callgrind::MISSING
    );
}

#[cfg(all(target_os = "linux", feature = "callgrind"))]
#[test]
fn linked_shim_still_requires_the_instruction_runner() {
    assert_eq!(
        panic_message(|| Instructions.start()),
        "CPU benchmarks require just bench run on the Linux instruction runner"
    );
}

#[cfg(all(target_os = "linux", feature = "callgrind"))]
#[test]
fn linked_shim_stop_runs_as_a_no_op_outside_valgrind() {
    assert_eq!(Instructions.end(()), std::time::Duration::ZERO);
}
