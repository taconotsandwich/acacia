use std::fs;

use super::rust_lld_path_with_limit;

fn rustc_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join("toolchain/bin/rustc")
}

fn host_bin(root: &std::path::Path, host: &str) -> std::path::PathBuf {
    root.join("toolchain/lib/rustlib").join(host).join("bin")
}

#[test]
fn rust_lld_inventory_accepts_the_exact_host_entry_limit() {
    let temporary = tempfile::tempdir().unwrap();
    let rustc = rustc_path(temporary.path());
    fs::create_dir_all(rustc.parent().unwrap()).unwrap();
    fs::write(&rustc, b"rustc").unwrap();
    let linker_directory = host_bin(temporary.path(), "host-a");
    fs::create_dir_all(&linker_directory).unwrap();
    let linker = linker_directory.join(format!("rust-lld{}", std::env::consts::EXE_SUFFIX));
    fs::write(&linker, b"lld").unwrap();
    fs::create_dir_all(host_bin(temporary.path(), "host-b")).unwrap();

    assert_eq!(
        rust_lld_path_with_limit(&rustc, 2).unwrap(),
        linker.canonicalize().unwrap()
    );
}

#[test]
fn rust_lld_inventory_rejects_the_first_host_beyond_the_limit() {
    let temporary = tempfile::tempdir().unwrap();
    let rustc = rustc_path(temporary.path());
    fs::create_dir_all(rustc.parent().unwrap()).unwrap();
    fs::write(&rustc, b"rustc").unwrap();
    fs::create_dir_all(host_bin(temporary.path(), "host-a")).unwrap();
    fs::create_dir_all(host_bin(temporary.path(), "host-b")).unwrap();

    let error = rust_lld_path_with_limit(&rustc, 1).unwrap_err();
    assert!(error.contains("exceeds the 1-entry limit"));
}
