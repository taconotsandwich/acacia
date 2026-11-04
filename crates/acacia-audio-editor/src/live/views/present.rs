//! Keeping a view's cost bounded: it draws at a fixed rate however fast frames
//! come, and writes only what changed.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use acacia_editor_rs::UiPresentation;
use acacia_editor_rs::ui::UiDocumentInstanceId;

/// One slot a view's worker thread leaves its newest word in.
#[derive(Debug)]
pub struct Mailbox<T>(Mutex<Option<T>>);

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T> Mailbox<T> {
    pub fn put(&self, word: T) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(word);
    }

    pub fn take(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// The time between redraws of a view.
pub const VIEW_REFRESH: Duration = Duration::from_millis(100);

/// Says when a view may draw next.
#[derive(Clone, Debug)]
pub struct Refresh {
    every: Duration,
    last: Option<Instant>,
}

impl Default for Refresh {
    fn default() -> Self {
        Self {
            every: VIEW_REFRESH,
            last: None,
        }
    }
}

impl Refresh {
    /// Whether to draw now. A yes counts as the draw.
    pub fn due(&mut self, now: Instant) -> bool {
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < self.every)
        {
            return false;
        }
        self.last = Some(now);
        true
    }

    /// Draw at the next chance, as after something the user did.
    pub fn hurry(&mut self) {
        self.last = None;
    }
}

/// What a document was last told, by binding name.
#[derive(Default)]
pub struct Shown {
    document: Option<UiDocumentInstanceId>,
    values: HashMap<&'static str, String>,
    writes: u64,
}

impl Shown {
    /// Whether `value` differs from what the binding holds, noting it if so.
    pub fn changed(&mut self, binding: &'static str, value: &str) -> bool {
        if self.values.get(binding).is_some_and(|held| held == value) {
            return false;
        }
        self.values.insert(binding, value.to_owned());
        self.writes += 1;
        true
    }

    /// Bring the bindings up to date. A remounted document holds nothing, so it
    /// gets everything again; before one mounts there is nothing to write.
    pub fn write(
        &mut self,
        ui: &UiPresentation,
        values: &[(&'static str, &str)],
    ) -> Result<(), String> {
        let Some(document) = ui.document_instance()? else {
            return Ok(());
        };
        if self.document != Some(document) {
            self.document = Some(document);
            self.values.clear();
        }
        for (binding, value) in values {
            if self.changed(binding, value) {
                ui.set_binding(binding, *value)?;
            }
        }
        Ok(())
    }

    /// How many writes this has let through.
    pub fn writes(&self) -> u64 {
        self.writes
    }
}
