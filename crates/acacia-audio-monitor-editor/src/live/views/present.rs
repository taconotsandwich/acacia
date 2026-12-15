//! Keeping a view's cost bounded: it draws at a fixed rate however fast frames
//! come, and writes only what changed.

use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};

use acacia_editor_rs::EditorGui;
use acacia_editor_rs::ui::UiDocumentInstanceId;

/// Failure when writing live view bindings to an editor window's presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentError {
    Presentation(String),
    SetBinding { binding: &'static str, reason: String },
}

impl fmt::Display for PresentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Presentation(message) => write!(f, "{message}"),
            Self::SetBinding { reason, .. } => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for PresentError {}

pub type Mailbox<T> = acacia_audio_session_editor::Mailbox<Option<T>>;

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
    /// gets everything again; before the window's canvas or document mounts
    /// there is nothing to write. A failing GUI is an error.
    pub fn write<T: 'static>(
        &mut self,
        gui: &EditorGui<T>,
        values: &[(&'static str, &str)],
    ) -> Result<(), PresentError> {
        let Some(ui) = gui.presentation().map_err(PresentError::Presentation)? else {
            return Ok(());
        };
        let Some(document) = ui.document_instance().map_err(PresentError::Presentation)? else {
            return Ok(());
        };
        if self.document != Some(document) {
            self.document = Some(document);
            self.values.clear();
        }
        for (binding, value) in values {
            if self.changed(binding, value) {
                ui.set_binding(binding, *value)
                    .map_err(|reason| PresentError::SetBinding { binding, reason })?;
            }
        }
        Ok(())
    }

    /// How many writes this has let through.
    pub fn writes(&self) -> u64 {
        self.writes
    }
}
