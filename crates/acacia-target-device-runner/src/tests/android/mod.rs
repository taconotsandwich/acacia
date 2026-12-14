use super::*;

#[test]
fn detect_failure_reports_acacia_runtime_errors_and_owned_crashes() {
    assert_eq!(
        detect_failure("I/acacia: starting Acacia project 'demo'\n", "com.acacia.demo"),
        None
    );
    assert_eq!(
        detect_failure(
            "E/acacia: render graph execution failed: bad pipeline\n",
            "com.acacia.demo"
        ),
        Some("E/acacia: render graph execution failed: bad pipeline")
    );
    assert_eq!(
        detect_failure(
            "E/AndroidRuntime: FATAL EXCEPTION: main\nE/AndroidRuntime: Process: com.acacia.demo, PID: 99\n",
            "com.acacia.demo"
        ),
        Some("E/AndroidRuntime: FATAL EXCEPTION: main")
    );
    assert_eq!(
        detect_failure(
            "E/AndroidRuntime: FATAL EXCEPTION: main\nE/AndroidRuntime: Process: com.android.unrelated, PID: 12\n",
            "com.acacia.demo"
        ),
        None
    );
}
