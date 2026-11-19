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

/// Asserts `actual` equals a fixture this suite authors under `testdata/serialization/`,
/// which the managed suite reads; `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` writes it first.
pub fn authored_fixture(name: &str, actual: &[u8]) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization")
        .join(name);
    if std::env::var("ACACIA_UPDATE_SERIALIZATION_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, actual).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    }
    let expected = fixture(name);
    assert_eq!(expected, actual, "{name} no longer matches its fixture");
    expected
}
