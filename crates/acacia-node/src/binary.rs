include!("binary/layout.rs");
include!("binary/references.rs");
include!("binary/scripts.rs");
#[cfg(any(feature = "authoring", test))]
include!("binary/write.rs");
include!("binary/read.rs");
include!("tests/binary/mod.rs");
