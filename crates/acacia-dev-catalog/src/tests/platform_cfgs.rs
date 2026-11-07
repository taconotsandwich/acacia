use super::platform_cfg;

#[test]
fn only_a_platform_predicate_counts() {
    assert!(
        platform_cfg("#[cfg(any(test, target_os = \"macos\"))] mod mac;")
            .is_some_and(|cfg| cfg.starts_with("cfg(") && cfg.contains("target_os"))
    );
    assert!(platform_cfg("fn f() -> bool { cfg!(windows) }").is_some());
    assert!(platform_cfg("#[cfg_attr(unix, path = \"unix.rs\")] mod sys;").is_some());
    assert!(platform_cfg("macro_rules! m { () => { #[cfg(unix)] fn f() {} } }").is_some());
    for source in [
        "#[cfg(any(target_arch = \"wasm32\", unix))] mod web;",
        "#[cfg(not(target_arch = \"aarch64\"))] mod native;",
        "#[cfg(target_family = \"unix\")] mod unix;",
    ] {
        assert!(platform_cfg(source).is_some(), "{source}");
    }
    for source in [
        "#[cfg(all(feature = \"parallel\", not(target_arch = \"wasm32\")))] mod parallel;",
        "#[cfg(any(target_family = \"wasm\", target_os = \"none\", target_os = \"unknown\"))] mod bare;",
        "#[cfg(test)] mod tests;",
        "#[cfg(feature = \"windows\")] mod feature;",
        "#[cfg_attr(test, allow(unix))] fn f() {}",
        "// cfg(unix)\nconst DOC: &str = \"cfg(windows)\";",
    ] {
        assert_eq!(platform_cfg(source), None, "{source}");
    }
}
