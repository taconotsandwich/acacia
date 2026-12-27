use criterion::measurement::{Measurement, ValueFormatter, WallTime};
use std::time::Duration;

/// The registry invokes Criterion in fixed-work test mode. Counts are read
/// from Callgrind dumps; Criterion's duration accumulator is unused.
#[derive(Clone, Copy, Default)]
pub struct Instructions;

impl Measurement for Instructions {
    type Intermediate = ();
    type Value = Duration;

    fn start(&self) {
        callgrind::start();
    }

    fn end(&self, _: ()) -> Duration {
        callgrind::stop();
        Duration::ZERO
    }

    fn add(&self, left: &Duration, right: &Duration) -> Duration {
        *left + *right
    }
    fn zero(&self) -> Duration {
        Duration::ZERO
    }
    fn to_f64(&self, value: &Duration) -> f64 {
        WallTime.to_f64(value)
    }
    fn formatter(&self) -> &dyn ValueFormatter {
        WallTime.formatter()
    }
}

/// The Valgrind Callgrind client requests, via `crabgrind`.
#[cfg(all(target_os = "linux", feature = "callgrind"))]
mod callgrind {
    const _: () = assert!(
        crabgrind::VALGRIND_AVAILABLE,
        "acacia-benchmark-support/callgrind requires Valgrind headers on Linux"
    );

    #[unsafe(no_mangle)]
    pub extern "C" fn acacia_callgrind_start() {
        crabgrind::callgrind::start_instrumentation();
        crabgrind::callgrind::zero_stats();
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn acacia_callgrind_stop() {
        crabgrind::callgrind::stop_instrumentation();
        crabgrind::callgrind::dump_stats(None);
    }

    pub(super) fn start() {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        assert!(
            *ENABLED.get_or_init(|| std::env::var_os("ACACIA_BENCH_CALLGRIND").is_some()),
            "CPU benchmarks require just bench run on the Linux instruction runner"
        );
        acacia_callgrind_start();
    }

    pub(super) fn stop() {
        acacia_callgrind_stop();
    }
}

/// Without the shim there is no count to take, so every measurement fails
/// instead of reporting one.
#[cfg(not(all(target_os = "linux", feature = "callgrind")))]
mod callgrind {
    pub(super) const MISSING: &str = "instruction measurement needs the Callgrind shim, which \
        acacia-benchmark-support links only on Linux with its callgrind feature; run CPU \
        benchmarks through just bench run, which turns the feature on";

    pub(super) fn start() {
        panic!("{MISSING}");
    }

    pub(super) fn stop() {
        panic!("{MISSING}");
    }
}

#[macro_export]
macro_rules! instruction_group {
    ($name:ident,$($target:path),+ $(,)?) => {
        criterion::criterion_group! {
            name = $name;
            config = criterion::Criterion::default().with_measurement($crate::Instructions);
            targets = $($target),+
        }
    };
}

#[cfg(test)]
#[path = "tests/instructions.rs"]
mod tests;
