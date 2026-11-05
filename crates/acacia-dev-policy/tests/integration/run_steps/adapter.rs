//! A step that fails or times out ends its reason with what its ready probes
//! printed last, so a GPU step's failure names the adapter it ran on. The
//! adapter probe stands for probe::gpu-adapter-*; the first step runs it and
//! the others reuse its result.

use super::*;

const ADAPTER: &str =
    "gpu adapter: 'Fake GPU' on fake, driver fake 1.2.3: Fake LLVM 9.9, class Cpu";

#[test]
fn a_failed_or_timed_out_step_names_the_adapter_its_probe_found() {
    let output = Catalog::new().run(&["check", "adapter", "--keep-going"]);
    assert_exit(&output, 1);
    assert_step(
        &output,
        "adapter.fail",
        "failed",
        &format!("exit 3; {ADAPTER})"),
    );
    assert_step(
        &output,
        "adapter.empty",
        "failed",
        &format!("ran 0 tests; {ADAPTER})"),
    );
    assert_step(
        &output,
        "adapter.slow",
        "timed-out",
        &format!("outlived the 1s timeout; {ADAPTER})"),
    );
    assert_step(&output, "adapter.pass", "passed", "");
}
