//! Editor window state: the fields a window names, stored as one value tree and read
//! Strict, the way a C# window stores its serialized fields.

use acacia_tree::{LoadMode, Table, TreeError, TreeReader, TreeWriter};

use crate::EditorWindow;

/// Why capturing or restoring a Rust editor window's serialized fields failed.
#[derive(Debug, thiserror::Error)]
pub enum WindowStateError {
    #[error("{0}")]
    Tree(#[source] TreeError),
    #[error("{0}")]
    CaptureBeforeRestore(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("{0}")]
    Rollback(#[source] TreeError),
}

/// The `AVAL` bytes of the window fields `write` adds.
pub fn capture_window(
    write: impl FnOnce(&mut TreeWriter, &mut Table) -> Result<(), TreeError>,
) -> Result<Vec<u8>, WindowStateError> {
    acacia_tree::write_fields_with(write).map_err(WindowStateError::Tree)
}

/// Reads `bytes` into `window` Strict with `read`, which reads the fields `known` names.
/// A tree that fails to read leaves the window as it was: the fields read before the
/// failure go back to the values captured first, and the error names the failing path.
pub fn restore_window<T: EditorWindow>(
    window: &mut T,
    bytes: &[u8],
    known: &[&str],
    read: impl for<'a> Fn(&mut T, &mut TreeReader<'a>, &'a Table, &mut usize) -> Result<(), TreeError>,
) -> Result<(), WindowStateError> {
    let before = window
        .capture_fields()
        .map_err(WindowStateError::CaptureBeforeRestore)?;
    let apply = |window: &mut T, bytes: &[u8]| {
        acacia_tree::read_fields_with(bytes, LoadMode::Strict, known, |reader, table, found| {
            read(window, reader, table, found)
        })
    };
    apply(window, bytes).or_else(|error| {
        apply(window, &before).map_err(WindowStateError::Rollback)?;
        Err(WindowStateError::Tree(error))
    })
}
