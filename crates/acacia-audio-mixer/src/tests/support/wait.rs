use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

pub(crate) const PATIENCE: Duration = Duration::from_secs(20);

#[cfg(not(target_arch = "wasm32"))]
#[track_caller]
pub(crate) fn wait_until<T>(
    what: &str,
    patience: Option<Duration>,
    mut condition: impl FnMut() -> Option<T>,
) -> T {
    let deadline = Instant::now() + patience.unwrap_or(PATIENCE);
    loop {
        if let Some(value) = condition() {
            return value;
        }
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
