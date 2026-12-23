//! How long an `observe` request waits for something to tell.

use crate::EditorClientError;
use acacia_editor_protocol::agentic::{ObserveArguments, MAX_OBSERVE_WAIT_MS};
use acacia_editor_protocol::jobs::JobStatus;
use acacia_editor_protocol::EditorHostResponse;
use std::time::Duration;
use tokio::time::Instant;

/// The time between two looks at what is observed.
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// The wait an `observe` request asks for. Whoever answers it looks at once, and
/// again until a look has something to tell or the wait is over.
pub struct ObserveWait {
    deadline: Instant,
}

impl ObserveWait {
    /// Take the wait out of `args`, which then ask for one look.
    pub fn take_from(args: &mut ObserveArguments) -> Result<Self, EditorClientError> {
        let wait_ms = args.wait_ms.take().unwrap_or(0);
        if wait_ms > MAX_OBSERVE_WAIT_MS {
            return Err(EditorClientError::ObserveWaitTooLong {
                wait_ms,
                max_wait_ms: MAX_OBSERVE_WAIT_MS,
            });
        }
        Ok(Self {
            deadline: Instant::now() + Duration::from_millis(wait_ms),
        })
    }

    /// Whether the look that answered `response` is the last one. If it is not,
    /// this returns when the next one is due, with `args` moved past the last.
    pub async fn ends_with(
        &self,
        args: &mut ObserveArguments,
        response: &EditorHostResponse,
    ) -> Result<bool, EditorClientError> {
        let page = serde_json::to_value(&response.value).map_err(EditorClientError::Json)?;
        if !response.is_success()
            || JobStatus::of_page(&page).is_some_and(|status| status.is_terminal())
            || page["gap"] == true
            || page["events"].as_array().is_some_and(|events| !events.is_empty())
            || Instant::now() >= self.deadline
        {
            return Ok(true);
        }
        args.cursor = page["cursor"].as_str().map(str::to_owned);
        tokio::time::sleep_until(self.deadline.min(Instant::now() + LOOK_INTERVAL)).await;
        Ok(false)
    }
}
