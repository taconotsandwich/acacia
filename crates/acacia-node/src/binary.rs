mod entries;
mod layout;
pub mod read;
mod read_fault;
mod read_layout;
#[cfg(feature = "node-references")]
mod references;
mod scripts;
mod value_intern;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod write;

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
    pub const HEADER_SIZE: usize = super::layout::HEADER_SIZE;
    /// Stride of a node record with every optional field defaulted away. A
    /// file's real stride depends on its field mask.
    pub const BASE_NODE_RECORD_SIZE: usize = super::layout::BASE_NODE_RECORD_SIZE;
    pub const COMPONENT_BLOB_SIZE: usize = super::layout::COMPONENT_BLOB_SIZE;
    pub const ENTRY_SIZE: usize = super::layout::ENTRY_SIZE;
}
