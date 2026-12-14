#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::vec::Vec;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::error::NodeError;

use super::entries::Entries;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::entries::EntryBuilder;
use super::read_fault::ReadContext;
use super::read_fault::ReadContextIssue;
use super::read_fault::ReadFault;
use super::value_intern::decode_packed_value;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::value_intern::{ValueStringCounts, encode_packed_value};

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) fn write_scripts_blob(
    scripts: &acacia_binary::Table,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<Vec<u8>, NodeError> {
    encode_packed_value(&acacia_binary::Value::Table(scripts.clone()), counts, entries)
}

/// Decode the sole packed scripts representation back into a `scripts` table.
pub(super) fn read_scripts_blob<'a>(
    bytes: &[u8],
    entries: &Entries<'a>,
    context: ReadContext<'a>,
) -> Result<acacia_binary::Table, ReadFault<'a>> {
    let value = decode_packed_value(bytes, entries).map_err(|error| ReadFault::Context {
        context,
        issue: ReadContextIssue::Binary(error),
    })?;
    match value {
        acacia_binary::Value::Table(table) => Ok(table),
        _ => Err(ReadFault::Context {
            context,
            issue: ReadContextIssue::Static("payload is not a table"),
        }),
    }
}
