use super::init_logging;

#[test]
fn init_logging_is_idempotent() {
    init_logging();
    init_logging();
}

#[cfg(all(
    feature = "application",
    not(all(feature = "tracing-max-off", not(debug_assertions)))
))]
#[test]
fn application_console_joins_the_boot_subscriber() {
    init_logging();
    let (sender, receiver) = acacia_console::LogCollector::channel();
    let mut app = acacia_app::App::new();
    app.add_resource(crate::application::subscribe_logs(sender));
    tracing::error!(target: "acacia_runtime", "application console subscription test");
    assert!(
        receiver
            .drain(100)
            .iter()
            .any(|entry| entry.message == "application console subscription test")
    );
    drop(app);
    // The boot subscriber is process-wide, so tests on other threads may have
    // logged into this channel before the drop closed it.
    receiver.drain(usize::MAX);
    assert!(receiver.is_disconnected());
}
