
use super::*;

#[test]
fn subprocess_execution_fails_closed_without_descendant_containment() {
    let mut command = Command::new("command-that-must-not-start");
    let error = spawn_isolated_process(&mut command, Instant::now() + Duration::from_secs(1))
        .err()
        .expect("non-Unix execution must fail before spawning");

    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(error.to_string().contains("descendant containment"));
}
