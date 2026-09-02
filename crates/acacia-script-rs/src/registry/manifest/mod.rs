//! Validation and ownership conversion for plugin-provided script manifests.

mod decode;
mod entry;
mod records;

pub(super) use decode::read_manifest_str;
pub(super) use entry::{build_entry, callback_index};
pub(super) use records::decode_record_fields;
