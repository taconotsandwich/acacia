use alloc::format;
use alloc::string::{String, ToString};
#[cfg(all(test, feature = "std"))]
use alloc::vec;
use alloc::vec::Vec;

include!("binary/layout.rs");
include!("binary/read_fault.rs");
include!("binary/entries.rs");
include!("binary/value_intern.rs");
include!("binary/references.rs");
include!("binary/scripts.rs");
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
include!("binary/write.rs");
include!("binary/read_layout.rs");
include!("binary/read.rs");
#[cfg(all(test, feature = "std"))]
include!("tests/binary/mod.rs");
#[cfg(all(test, feature = "std"))]
include!("binary/tests.rs");

#[doc(hidden)]
pub mod test_layout {
    pub const HEADER_SIZE: usize = super::HEADER_SIZE;
    pub const NODE_RECORD_SIZE: usize = super::NODE_RECORD_SIZE;
    pub const COMPONENT_BLOB_SIZE: usize = super::COMPONENT_BLOB_SIZE;
    pub const ENTRY_SIZE: usize = super::ENTRY_SIZE;
}
