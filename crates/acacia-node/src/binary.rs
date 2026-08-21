use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

include!("binary/layout.rs");
include!("binary/references.rs");
include!("binary/scripts.rs");
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
include!("binary/write.rs");
include!("binary/read.rs");
#[cfg(all(test, feature = "std"))]
include!("tests/binary/mod.rs");
