use std::time::Duration;

use super::libtest_step;
use crate::cargo_target::CargoTestTarget;
use crate::verify::{HostPlatform, LibtestSelection, LibtestSuite, Step};

pub(super) fn steps() -> Vec<Step> {
    vec![
        libtest_step(
            "isolation.profiler-tracy-tests",
            "optional Tracy scope and timestamp clock tests",
            vec![
                "test",
                "--locked",
                "-p",
                "acacia-profiler",
                "--all-features",
                "--lib",
                "-j2",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new("acacia-profiler", CargoTestTarget::Lib)],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600)),
        libtest_step(
            "isolation.render-timestamp-tests",
            "nonblocking GPU profiling ownership tests",
            vec![
                "test",
                "--locked",
                "-p",
                "acacia-render",
                "--lib",
                "--features",
                "profiler-tracy-gpu,parallel",
                "-j2",
                "gpu_profiler::tests::",
            ],
            LibtestSelection::new(Some("gpu_profiler::tests::"), false, false),
            vec![LibtestSuite::new("acacia-render", CargoTestTarget::Lib)],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(900)),
    ]
}
