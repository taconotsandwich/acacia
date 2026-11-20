//! A permission the system answers too slowly for a frame to ask.
//!
//! On macOS, reading the microphone permission is a blocking round trip to the
//! privacy daemon: ten milliseconds on an idle machine, over a second on a busy
//! one. On Android it is two calls through JNI into the activity, and the
//! permission check may cross to the system server. The engine reads the
//! permission every frame, so a thread of its own does the asking and a frame
//! reads what that thread last heard.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
test_access! {

type Answer<T> = Result<T, String>;
}

test_access! {

/// What the system last said.
#[derive(Debug)]
pub(super) struct Watched<T>(Arc<Mutex<Answer<T>>>);
}

impl<T: Clone + Send + 'static> Watched<T> {
    test_access! {
        /// Ask once here, so the first read has a real answer, and then again every
        /// `period` for as long as this lives.
        pub(super) fn start(
            mut ask: impl FnMut() -> Answer<T> + Send + 'static,
            period: Duration,
        ) -> Self {
            let answer = Arc::new(Mutex::new(ask()));
            let shared = Arc::downgrade(&answer);
            let thread = std::thread::Builder::new()
                .name("acacia-audio-permission".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(period);
                        let heard = ask();
                        let Some(answer) = shared.upgrade() else {
                            return;
                        };
                        *answer.lock().unwrap_or_else(PoisonError::into_inner) = heard;
                    }
                });
            if let Err(error) = thread {
                *answer.lock().unwrap_or_else(PoisonError::into_inner) =
                    Err(format!("Nothing can watch the permission: {error}"));
            }
            Self(answer)
        }
    }

    test_access! {

        /// What the system last said, at once.
        pub(super) fn latest(&self) -> Answer<T> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }
}

#[cfg(test)]
#[path = "../../tests/input/permission_watch.rs"]
pub(crate) mod tests;
