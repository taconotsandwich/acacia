use std::time::{Duration, Instant};

pub(crate) const PATIENCE: Duration = Duration::from_secs(20);

#[track_caller]
pub(crate) fn wait_until<T>(
    what: &str,
    patience: Option<Duration>,
    mut condition: impl FnMut() -> Option<T>,
) -> Result<T, String> {
    let deadline = Instant::now() + patience.unwrap_or(PATIENCE);
    loop {
        if let Some(value) = condition() {
            return Ok(value);
        }
        if Instant::now() >= deadline {
            return Err(what.to_owned());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
