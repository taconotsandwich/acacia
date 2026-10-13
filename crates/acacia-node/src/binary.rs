use alloc::format;
use alloc::string::ToString;
// The owned string type survives only in code a capability feature gates: the
// reference fault's validation message and the writer's interning counts.
#[cfg(any(
    feature = "authoring",
    feature = "node-references",
    all(test, feature = "std")
))]
use alloc::string::String;
use alloc::sync::Arc;
#[cfg(all(test, feature = "std"))]
use alloc::vec;
use alloc::vec::Vec;

include!("binary/layout.rs");
include!("binary/read_fault.rs");
include!("binary/entries.rs");
include!("binary/value_intern.rs");
#[cfg(feature = "node-references")]
include!("binary/references.rs");
include!("binary/scripts.rs");
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
include!("binary/write.rs");
include!("binary/read_layout.rs");
include!("binary/read.rs");
#[cfg(all(test, feature = "std"))]
#[path = "tests/binary/packed_entry_tests/mod.rs"]
mod packed_entry_tests;
#[cfg(all(test, feature = "std"))]
#[path = "tests/binary/reference_capability_tests/mod.rs"]
mod reference_capability_tests;
#[cfg(all(test, feature = "std"))]
#[path = "tests/binary/mod.rs"]
mod tests;

#[doc(hidden)]
pub mod test_layout {
    pub const HEADER_SIZE: usize = super::HEADER_SIZE;
    /// Stride of a node record with every optional field defaulted away. A
    /// file's real stride depends on its field mask.
    pub const BASE_NODE_RECORD_SIZE: usize = super::BASE_NODE_RECORD_SIZE;
    pub const COMPONENT_BLOB_SIZE: usize = super::COMPONENT_BLOB_SIZE;
    pub const ENTRY_SIZE: usize = super::ENTRY_SIZE;
}
