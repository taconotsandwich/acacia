//! A change kept from the game. How it stands is worked out from the file each
//! time, so undo and redo move it without telling it.

use super::authored::authored;
use super::error::RemoteMixError;
use super::mapping::{RemoteTarget, RemoteValue};

/// One value played on the game, not yet given up or known to be in the file.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteChange {
    pub target: RemoteTarget,
    pub value: RemoteValue,
    /// What the file held when this was played, which an outside edit moves it from.
    pub base: Option<RemoteValue>,
    /// The run of the game it was played on.
    pub runtime: u64,
}

/// How a change stands against the file.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// The file still holds what it did, and saving would change it.
    Pending,
    /// The file holds this value.
    Saved,
    /// Someone else changed the same place. Saving would lose one of the two.
    Conflict { file: Option<RemoteValue> },
    /// The place the change belongs in is gone.
    Blocked(String),
}

impl RemoteChange {
    /// How this stands against `text`, the file it lives in.
    pub fn standing(&self, text: Result<&str, RemoteMixError>) -> Standing {
        match text.and_then(|text| authored(&self.target, text)) {
            Err(reason) => Standing::Blocked(reason.to_string()),
            Ok(now) if now.as_ref() == Some(&self.value) => Standing::Saved,
            Ok(now) if now == self.base => Standing::Pending,
            Ok(file) => Standing::Conflict { file },
        }
    }

    /// One line on the change as it stands.
    pub fn text(&self, standing: &Standing, runtime: Option<u64>) -> String {
        let what = self.target.text();
        let value = self.value.text();
        let state = match standing {
            Standing::Pending => "not saved".to_owned(),
            Standing::Saved => "saved".to_owned(),
            Standing::Conflict { file } => format!(
                "conflict: the file now holds {}",
                file.as_ref().map_or("nothing".to_owned(), RemoteValue::text)
            ),
            Standing::Blocked(reason) => format!("cannot save: {reason}"),
        };
        let earlier = if runtime.is_some_and(|now| now != self.runtime) {
            " (played on an earlier run)"
        } else {
            ""
        };
        format!("{what}: {value}, {state}{earlier}")
    }
}

/// Keep what was played: a place played before keeps its row. A new play on a
/// file that has moved takes the file as it stands, as the author has now seen it.
pub(super) fn keep(
    rows: &mut Vec<RemoteChange>,
    target: RemoteTarget,
    value: RemoteValue,
    runtime: u64,
    text: Result<&str, RemoteMixError>,
) {
    let held = text
        .as_ref()
        .ok()
        .and_then(|text| authored(&target, text).ok())
        .flatten();
    if let Some(row) = rows.iter_mut().find(|row| row.target == target) {
        if row.standing(text) != Standing::Pending {
            row.base = held;
        }
        row.value = value;
        row.runtime = runtime;
        return;
    }
    rows.push(RemoteChange {
        target,
        value,
        base: held,
        runtime,
    });
}

/// The rows a text names, counted from one. Blank means every row.
pub fn parse_rows(text: &str, count: usize) -> Result<Vec<usize>, RemoteMixError> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        return Ok((0..count).collect());
    }
    let mut rows = Vec::new();
    for word in words {
        let row: usize = word.parse().map_err(|source| RemoteMixError::InvalidRowNumber {
            value: word.to_owned(),
            source,
        })?;
        if row == 0 || row > count {
            return Err(RemoteMixError::RowOutOfRange { row });
        }
        if !rows.contains(&(row - 1)) {
            rows.push(row - 1);
        }
    }
    rows.sort_unstable();
    Ok(rows)
}
