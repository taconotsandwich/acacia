use super::*;

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

#[test]
fn ordinary_calls_and_small_response_files_stay_cached() {
    assert!(!needs_direct_compiler(&args(&["--version"]), |_| None));
    assert!(!needs_direct_compiler(
        &args(&["rustc.exe", "--version"]),
        |_| None
    ));
    assert!(!needs_direct_compiler(
        &args(&["rustc.exe", "@small.rsp"]),
        |_| { Some("--crate-name\nprobe\nsource with spaces.rs\n".into()) }
    ));
}

#[test]
fn large_rust_response_files_select_the_original_compiler() {
    for compiler in ["rustc.exe", "clippy-driver.exe"] {
        let original = args(&[compiler, "@a path with spaces.rsp"]);
        assert!(needs_direct_compiler(&original, |path| {
            assert_eq!(path, Path::new("a path with spaces.rsp"));
            Some("--cfg\nfeature=\"padding\"\n".repeat(2_000))
        }));
    }
}

#[test]
fn the_limit_counts_utf16_and_combines_response_files() {
    let original = args(&["rustc.exe", "@first", "@second"]);
    assert!(needs_direct_compiler(&original, |_| Some(
        "界".repeat(9_000)
    )));
    assert!(!needs_direct_compiler(
        &args(&["rustc.exe", "@one"]),
        |_| { Some("界".repeat(9_000)) }
    ));
}

#[test]
fn other_compilers_and_unreadable_files_keep_upstream_error_handling() {
    assert!(!needs_direct_compiler(&args(&["cl.exe", "@large"]), |_| {
        Some("x".repeat(100_000))
    }));
    assert!(!needs_direct_compiler(
        &args(&["rustc.exe", "@missing"]),
        |_| None
    ));
}
