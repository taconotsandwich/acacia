
use super::*;

#[test]
fn cargo_bloat_output_is_sorted_and_preserves_totals() {
    let parsed = parse_output(
            br#"{"file-size":1200,"text-section-size":900,"crates":[{"name":"small","size":20},{"name":"large","size":700}]}"#,
        )
        .unwrap();
    assert_eq!(parsed.file_bytes, 1200);
    assert_eq!(parsed.text_bytes, 900);
    assert_eq!(parsed.crates[0].name, "large");
    assert_eq!(parsed.crates[1].name, "small");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crates.tsv");
    write_report(&path, &parsed).unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "crate\ttext-bytes\n\
             @diagnostic-file\t1200\n\
             @text-section\t900\n\
             large\t700\n\
             small\t20\n"
    );
}

#[test]
fn cargo_bloat_output_rejects_empty_and_duplicate_contributions() {
    assert!(parse_output(br#"{"file-size":0,"text-section-size":0,"crates":[]}"#).is_err());
    assert!(
            parse_output(
                br#"{"file-size":10,"text-section-size":8,"crates":[{"name":"same","size":4},{"name":"same","size":4}]}"#
            )
            .is_err()
        );
}

#[test]
fn cargo_bloat_rebuild_uses_the_exact_baked_shader_library() {
    let command = cargo_bloat_command(
        Path::new("/generated/runtime-host"),
        "aarch64-apple-darwin",
        Path::new("/build/shaders.acsl"),
    );
    assert_eq!(
        command.get_current_dir(),
        Some(Path::new("/generated/runtime-host"))
    );
    assert_eq!(
        command
            .get_envs()
            .find(|(key, _)| *key == "ACACIA_SHADER_LIBRARY_PATH")
            .and_then(|(_, value)| value),
        Some(Path::new("/build/shaders.acsl").as_os_str())
    );
    assert_eq!(
        command
            .get_envs()
            .find(|(key, _)| *key == "ACACIA_SERVER")
            .map(|(_, value)| value),
        Some(None)
    );
}
