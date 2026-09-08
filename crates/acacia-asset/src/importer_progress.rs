use serde::{Deserialize, Serialize};

/// Describes work completed during an importer invocation.
///
/// `completed` and `total` share an importer-chosen unit, such as frames, bytes, or files. The
/// unit is not named because a caller cannot use it for anything beyond the ratio already given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ImportProgressUpdateFields",
    into = "ImportProgressUpdateFields"
)]
pub struct ImportProgressUpdate {
    /// Names the current stage in words suitable for display to a person.
    pub stage: String,
    /// Counts work completed in the importer's chosen unit.
    pub completed: u64,
    /// Gives the amount of work expected in the same unit, when it is known.
    ///
    /// This is `None` when the importer cannot know the count in advance, as is normal for a
    /// stream it has not finished reading.
    pub total: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportProgressUpdateFields {
    stage: String,
    completed: u64,
    total: Option<u64>,
}

impl ImportProgressUpdate {
    /// Creates a progress update whose completed count does not exceed a known total.
    pub fn new(
        stage: impl Into<String>,
        completed: u64,
        total: Option<u64>,
    ) -> Result<Self, ImportProgressUpdateError> {
        if let Some(total) = total {
            if completed > total {
                return Err(ImportProgressUpdateError { completed, total });
            }
        }
        Ok(Self {
            stage: stage.into(),
            completed,
            total,
        })
    }
}

impl TryFrom<ImportProgressUpdateFields> for ImportProgressUpdate {
    type Error = ImportProgressUpdateError;

    fn try_from(fields: ImportProgressUpdateFields) -> Result<Self, Self::Error> {
        Self::new(fields.stage, fields.completed, fields.total)
    }
}

impl From<ImportProgressUpdate> for ImportProgressUpdateFields {
    fn from(update: ImportProgressUpdate) -> Self {
        Self {
            stage: update.stage,
            completed: update.completed,
            total: update.total,
        }
    }
}

/// Reports that a progress update would place its completed count beyond its known total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("import progress completed count {completed} exceeds total {total}")]
pub struct ImportProgressUpdateError {
    completed: u64,
    total: u64,
}

/// Receives progress updates and cancellation state while an importer executes.
pub trait ImportProgressSink {
    /// Reports the importer's latest progress.
    fn report(&mut self, update: ImportProgressUpdate);

    /// Whether the caller has asked the running importer to stop.
    fn is_cancelled(&self) -> bool {
        false
    }
}

impl ImportProgressSink for () {
    fn report(&mut self, _update: ImportProgressUpdate) {}
}
