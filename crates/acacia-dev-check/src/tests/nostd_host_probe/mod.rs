use super::*;

#[test]
fn probe_build_args_select_the_requested_host_shape() {
    assert_eq!(
        probe_build_args(ProbeHost::Desktop),
        ["build", "--profile", "release", "--size-report"]
    );
    assert_eq!(
        probe_build_args(ProbeHost::Bare),
        [
            "build",
            "--profile",
            "release",
            "--target",
            "bare",
            "--size-report"
        ]
    );
}

#[test]
fn bare_manifest_edit_adds_both_platform_packages_once() {
    let manifest =
        "[engine.packages]\nenabled = [\"acacia-script-rs\", \"acacia-platform-build\"]\n";
    let edited = bare_manifest_packages_after_probe_edit(manifest).unwrap();
    let document = edited.parse::<DocumentMut>().unwrap();
    let packages = document["engine"]["packages"]["enabled"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|value| value.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        packages,
        [
            "acacia-script-rs",
            "acacia-platform-build",
            "acacia-platform-bare"
        ]
    );
}

#[test]
fn receipt_lists_sizes_and_each_staged_artifact() {
    assert_eq!(
        receipt_text(
            123,
            Some(456),
            &[
                "staged/acacia-runtime-linkcheck".to_string(),
                "staged/libacacia_host.a".to_string(),
            ]
        ),
        "status=ok\nexe_bytes=123\nstaticlib_bytes=456\nartifact=staged/acacia-runtime-linkcheck\nartifact=staged/libacacia_host.a\n"
    );
}
