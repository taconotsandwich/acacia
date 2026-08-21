use super::init_logging;

#[test]
fn init_logging_is_idempotent() {
    init_logging();
    init_logging();
}
