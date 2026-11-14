//! Golden `ATYP` bytes. The fixture lives in
//! `testdata/serialization/typed_payload/` at the repository root; regenerate
//! it with `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only for an intended
//! format change.

use std::fs;
use std::path::PathBuf;

use super::*;

const UPDATE_ENV: &str = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/typed_payload")
        .join(name)
}

#[test]
fn test_asset_encodes_to_its_fixture() {
    let actual = encode(ASSET_TYPE, &test_asset()).unwrap();
    let path = fixture_path("test_asset.atyp");
    if std::env::var(UPDATE_ENV).as_deref() == Ok("1") {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &actual).unwrap();
    }
    let expected = fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "missing fixture {}: {error}; run with {UPDATE_ENV}=1",
            path.display()
        )
    });
    assert_eq!(expected, actual);

    // Magic, version 1, then the type name as a u32-prefixed string.
    assert_eq!(&expected[0..4], b"ATYP");
    assert_eq!(&expected[4..6], &1u16.to_le_bytes());
    let name_len = u32::try_from(ASSET_TYPE.len()).unwrap();
    assert_eq!(&expected[6..10], &name_len.to_le_bytes());
    assert_eq!(&expected[10..10 + ASSET_TYPE.len()], ASSET_TYPE.as_bytes());
}

#[test]
fn fixture_decodes_to_test_asset() {
    let bytes = fs::read(fixture_path("test_asset.atyp")).unwrap();
    let decoded: TestAsset = decode(ASSET_TYPE, &bytes).unwrap();
    assert_eq!(decoded, test_asset());
}
