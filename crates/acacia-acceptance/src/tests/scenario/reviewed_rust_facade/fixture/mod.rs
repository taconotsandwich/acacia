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
