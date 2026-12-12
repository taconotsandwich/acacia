//! The crate's one integration test binary.

mod change_detection;
mod component_diagnostics;
mod phase_gate;
#[cfg(feature = "dimension-2d")]
mod transform_2d;

#[cfg(not(feature = "std"))]
static TEST_CONTEXT: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(not(feature = "std"))]
fn test_context() -> std::sync::MutexGuard<'static, ()> {
    TEST_CONTEXT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(feature = "std")]
struct TestContext;

#[cfg(feature = "std")]
fn test_context() -> TestContext {
    TestContext
}
