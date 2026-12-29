use super::*;

#[test]
fn filter_keeps_first_party_info() {
    assert!(should_capture(tracing::Level::INFO, "acacia_render", ""));
    assert!(should_capture(tracing::Level::DEBUG, "viewport", ""));
}

#[test]
fn filter_drops_third_party_info_and_debug_noise() {
    assert!(!should_capture(tracing::Level::INFO, "wgpu_core", ""));
    assert!(!should_capture(tracing::Level::DEBUG, "naga", ""));
    assert!(!should_capture(tracing::Level::TRACE, "wgpu_hal", ""));
}

#[test]
fn filter_keeps_third_party_warnings_and_errors() {
    assert!(should_capture(
        tracing::Level::WARN,
        "wgpu_core",
        "surface lost, recreating swapchain"
    ));
    assert!(should_capture(tracing::Level::ERROR, "naga", "shader compile failed"));
}

#[test]
fn filter_drops_trace_even_from_first_party() {
    // Per-frame draw-list diagnostics use trace; they must never reach the
    // console, including from acacia_* targets.
    assert!(!should_capture(tracing::Level::TRACE, "acacia_material", ""));
    assert!(!should_capture(tracing::Level::TRACE, "viewport", ""));
    assert!(!should_capture(tracing::Level::TRACE, "wgpu_hal", ""));
}

#[test]
fn filter_drops_vulkan_loader_noise_at_warn() {
    // Confirmed live dogfood spam (E25): the Vulkan loader's own
    // debug-utils messenger, forwarded by wgpu at WARN regardless of
    // whether validation layers are enabled.
    assert!(!should_capture(
        tracing::Level::WARN,
        "log",
        "GENERAL [Loader Message (0x0)]"
    ));
    assert!(!should_capture(
        tracing::Level::WARN,
        "log",
        "objects: (type: INSTANCE, hndl: 0x5638d5989990, name: ?)"
    ));
    assert!(!should_capture(
        tracing::Level::WARN,
        "log",
        "VALIDATION [UNASSIGNED-BestPractices]"
    ));
}

#[test]
fn filter_keeps_real_warn_even_from_the_vulkan_source() {
    // Only the loader-noise message shape is dropped; a genuine Vulkan
    // warning from the same "log" target still reaches the user.
    assert!(should_capture(
        tracing::Level::WARN,
        "log",
        "swapchain image acquisition timed out"
    ));
}

#[test]
fn filter_keeps_error_even_if_message_looks_like_loader_noise() {
    // ERROR always passes regardless of message shape or target, even if
    // it superficially resembles the loader-noise prefixes: a real error
    // must never be hidden.
    assert!(should_capture(
        tracing::Level::ERROR,
        "log",
        "GENERAL [Loader Message (0x0)]"
    ));
}

#[test]
fn an_event_reaches_the_console_with_its_fields_after_its_message() {
    use tracing_subscriber::layer::SubscriberExt;
    let (sender, logs) = crate::LogCollector::channel();
    let subscriber = tracing_subscriber::registry().with(ConsoleTracingLayer::new(sender));
    let error = std::io::Error::other("the disk is gone");
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        tracing::error!(target: "acacia_test", %error, attempt = 2, "the read failed");
        tracing::warn!(target: "acacia_test", path = "assets/a.png", cursor = 4, oldest = 9);
        tracing::warn!(target: "acacia_test", { log.target = "wgpu" }, "bridged from log");
    });
    let drained = logs.drain(10);
    assert!(
        drained.iter().all(|entry| entry.frame_number.is_none()),
        "tracing layer entries have no origin frame"
    );
    let messages: Vec<String> = drained.into_iter().map(|entry| entry.message.to_string()).collect();
    assert_eq!(
        messages,
        [
            "the read failed error=the disk is gone attempt=2",
            "path=\"assets/a.png\" cursor=4 oldest=9",
            "bridged from log",
        ]
    );
}
