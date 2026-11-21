use criterion::measurement::{Measurement, ValueFormatter, WallTime};
use std::time::Duration;

/// The registry invokes Criterion in fixed-work test mode. Counts are read
/// from Callgrind dumps; Criterion's duration accumulator is unused.
#[derive(Clone, Copy, Default)]
pub struct Instructions;

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn acacia_callgrind_start();
    fn acacia_callgrind_stop();
}

impl Measurement for Instructions {
    type Intermediate = ();
    type Value = Duration;

    fn start(&self) {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        assert!(
            *ENABLED.get_or_init(|| std::env::var_os("ACACIA_BENCH_CALLGRIND").is_some()),
            "CPU benchmarks require just bench run on the Linux instruction runner"
        );
        #[cfg(target_os = "linux")]
        // SAFETY: the shim issues argument-free Valgrind client requests only.
        unsafe {
            acacia_callgrind_start()
        };
        #[cfg(not(target_os = "linux"))]
        panic!("instruction gating requires the Linux runner");
    }

    fn end(&self, _: ()) -> Duration {
        #[cfg(target_os = "linux")]
        // SAFETY: the shim issues argument-free Valgrind client requests only.
        unsafe {
            acacia_callgrind_stop()
        };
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
