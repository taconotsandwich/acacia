use std::{path::Path, process::Command};

#[test]
fn mobile_benchmark_pins_match_dev_tools_toml() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let output = Command::new("node")
        .current_dir(&fixtures)
        .args(["--test", "mobile-benchmark.test.ts"])
        .output()
        .expect("run node --test on mobile-benchmark.test.ts");
    assert!(
        output.status.success(),
        "mobile-benchmark.test.ts failed ({}):\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
