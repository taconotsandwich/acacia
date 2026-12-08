use super::*;

#[test]
fn materialized_lock_snapshot_remains_authority_when_workspace_lock_moves() {
    let reviewed = parse_lockfile_bytes(
        b"version = 4\n[[package]]\nname = \"acacia-core\"\nversion = \"0.1.0\"\n",
        Path::new("/reviewed/Cargo.lock"),
        "reviewed lock",
    )
    .unwrap();
    let resolved = parse_lockfile_bytes(
            b"version = 4\n[[package]]\nname = \"acacia-rust-facade-probe\"\nversion = \"0.0.0\"\ndependencies = [\"acacia\"]\n[[package]]\nname = \"acacia-core\"\nversion = \"0.1.0\"\n",
            Path::new("/fixture/Cargo.lock"),
            "resolved lock",
        )
        .unwrap();
    let moved_workspace_lock = parse_lockfile_bytes(
        b"version = 4\n[[package]]\nname = \"acacia-core\"\nversion = \"9.9.9\"\n",
        Path::new("/reviewed/Cargo.lock"),
        "moved reviewed lock",
    )
    .unwrap();

    validate_lock_graph(&resolved, &reviewed).unwrap();
    assert!(
        validate_lock_graph(&resolved, &moved_workspace_lock)
            .unwrap_err()
            .contains("absent from the reviewed workspace lock graph")
    );
}

#[test]
fn read_utf8_and_toml_string_fragment_preserve_text_and_escape_quotes() {
    let dir = tempfile::tempdir().unwrap();
    let utf8_path = dir.path().join("probe.rs");
    fs::write(&utf8_path, "fn main() {}\n").unwrap();
    assert_eq!(read_utf8(&utf8_path, "probe").unwrap(), "fn main() {}\n");

    let invalid_path = dir.path().join("invalid.rs");
    fs::write(&invalid_path, [0xff, 0xfe]).unwrap();
    assert!(read_utf8(&invalid_path, "probe").unwrap_err().contains("was not UTF-8"));

    assert_eq!(
        toml_string_fragment(Path::new(r#"dir\sub"quote""#)).unwrap(),
        r#"dir\\sub\"quote\""#
    );
}
