use std::{
    fs::{self, OpenOptions},
    io::Write as _,
};

use super::*;

#[test]
fn bounded_reader_returns_exact_bytes() {
    let root = tempfile::tempdir().unwrap();
    let artifact = root.path().join("runtime.wasm");
    fs::write(&artifact, b"\0asm").unwrap();

    assert_eq!(
        read_bounded_nofollow_regular_file(&artifact, "artifact", 16, Some(4)).unwrap(),
        b"\0asm"
    );
}

#[test]
fn bounded_reader_rejects_oversized_sparse_file() {
    let root = tempfile::tempdir().unwrap();
    let artifact = root.path().join("oversized.wasm");
    File::create(&artifact).unwrap().set_len(17).unwrap();

    let error = read_bounded_nofollow_regular_file(&artifact, "artifact", 16, None).unwrap_err();
    assert!(error.to_string().contains("exceeds the 16-byte limit"));
}

#[test]
fn bounded_reader_rejects_expected_length_mismatch() {
    let root = tempfile::tempdir().unwrap();
    let artifact = root.path().join("runtime.so");
    fs::write(&artifact, b"elf").unwrap();

    let error = read_bounded_nofollow_regular_file(&artifact, "artifact", 16, Some(4)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("length 3 differs from expected 4")
    );
}

#[test]
fn bounded_reader_rejects_length_growth_after_open() {
    let root = tempfile::tempdir().unwrap();
    let artifact = root.path().join("runtime.js");
    fs::write(&artifact, b"const a=1;").unwrap();

    let error =
        read_bounded_nofollow_regular_file_after_open(&artifact, "artifact", 32, None, || {
            OpenOptions::new()
                .append(true)
                .open(&artifact)
                .and_then(|mut file| file.write_all(b"const b=2;"))
        })
        .unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("changed length while reading"),
        "{message}"
    );
    assert!(
        message.contains("before 10, read 11, after 20"),
        "{message}"
    );
}

#[cfg(unix)]
#[test]
fn bounded_reader_never_follows_a_file_symlink() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("target.asset");
    let artifact = root.path().join("linked.asset");
    fs::write(&target, b"secret").unwrap();
    symlink(&target, &artifact).unwrap();

    let error = read_bounded_nofollow_regular_file(&artifact, "artifact", 16, None).unwrap_err();
    assert!(
        error.to_string().contains("without following links"),
        "{error}"
    );
}
