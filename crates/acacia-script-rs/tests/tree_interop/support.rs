use std::path::Path;

/// The bytes of a C#-written fixture under `testdata/serialization/`.
pub fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The bytes of a fixture under `aval/tree/`.
pub fn tree_fixture(name: &str) -> Vec<u8> {
    fixture(&format!("aval/tree/{name}"))
}
