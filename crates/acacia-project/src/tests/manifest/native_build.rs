use super::*;

#[test]
fn native_build_steps_parse_valid_tables() {
    let manifest = parse_test_manifest(
        r#"
[build.native.vision]
run = ["swift", "build", "--configuration", "release"]
targets = ["macos", "ios", "ios-sim"]

[build.native.vision.outputs]
macos = ["libVision.dylib"]
ios = ["libVision.a"]
ios-sim = ["libVision.a"]

[build.native.audio_dsp]
run = ["cmake", "--build", "native/dsp"]
targets = ["linux", "windows"]
outputs = { linux = ["libdsp.so"], windows = ["dsp.dll"] }
"#,
    );

    assert_eq!(manifest.build.native.len(), 2);
    let vision = &manifest.build.native["vision"];
    assert_eq!(vision.run, vec!["swift", "build", "--configuration", "release"]);
    assert_eq!(vision.targets, vec!["macos", "ios", "ios-sim"]);
    assert_eq!(
        vision.outputs_for_target("macos"),
        Some(&["libVision.dylib".to_string()][..])
    );
    assert_eq!(vision.outputs_for_target("ios"), Some(&["libVision.a".to_string()][..]));
    assert_eq!(
        vision.outputs_for_target("ios-sim"),
        Some(&["libVision.a".to_string()][..])
    );
    assert!(vision.applies_to("macos"));
    assert!(!vision.applies_to("linux"));

    let dsp = &manifest.build.native["audio_dsp"];
    assert!(dsp.applies_to("linux"));
    assert!(dsp.applies_to("steamos"));
    assert_eq!(dsp.outputs_for_target("fedora"), Some(&["libdsp.so".to_string()][..]));
}

#[test]
fn native_build_step_exact_linux_distro_output_takes_precedence() {
    let manifest = parse_test_manifest(
        r#"
[build.native.helper]
run = ["make"]
targets = ["linux", "steamos"]

[build.native.helper.outputs]
linux = ["libhelper.so"]
steamos = ["libhelper-steam.so"]
"#,
    );
    let helper = &manifest.build.native["helper"];
    assert_eq!(
        helper.outputs_for_target("steamos"),
        Some(&["libhelper-steam.so".to_string()][..])
    );
    assert_eq!(
        helper.outputs_for_target("ubuntu"),
        Some(&["libhelper.so".to_string()][..])
    );
}

#[test]
fn native_build_step_rejects_invalid_step_ids_with_table_path() {
    for id in ["", "Vision", "-bad", "_bad", "bad/id", "bad.id"] {
        let toml = format!(
            r#"
[build.native."{id}"]
run = ["true"]
targets = ["macos"]
outputs = {{ macos = ["liba.dylib"] }}
"#
        );
        let error = ProjectManifest::from_toml(&with_engine_packages(&toml))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(&format!("[build.native.{id}]")),
            "id {id:?} error missing table path: {error}"
        );
    }
}

#[test]
fn native_build_step_rejects_non_table_and_unknown_fields_with_table_path() {
    let non_table = ProjectManifest::from_toml(&with_engine_packages(
        r#"
[build.native]
broken = "not-a-table"
"#,
    ))
    .unwrap_err()
    .to_string();
    assert!(non_table.contains("[build.native.broken]"), "{non_table}");

    let unknown_field = ProjectManifest::from_toml(&with_engine_packages(
        r#"
[build.native.vision]
run = ["true"]
targets = ["macos"]
outputs = { macos = ["liba.dylib"] }
extra = 1
"#,
    ))
    .unwrap_err()
    .to_string();
    assert!(unknown_field.contains("[build.native.vision]"), "{unknown_field}");
}

#[test]
fn native_build_step_rejects_invalid_run_and_targets_with_table_path() {
    let cases = [
        (
            "empty_run",
            r#"
[build.native.empty_run]
run = []
targets = ["macos"]
outputs = { macos = ["liba.dylib"] }
"#,
            "[build.native.empty_run]",
        ),
        (
            "blank_program",
            r#"
[build.native.blank_program]
run = ["   "]
targets = ["macos"]
outputs = { macos = ["liba.dylib"] }
"#,
            "[build.native.blank_program]",
        ),
        (
            "empty_targets",
            r#"
[build.native.empty_targets]
run = ["true"]
targets = []
outputs = {}
"#,
            "[build.native.empty_targets]",
        ),
        (
            "unknown_target",
            r#"
[build.native.unknown_target]
run = ["true"]
targets = ["plan9"]
outputs = { plan9 = ["liba.so"] }
"#,
            "[build.native.unknown_target]",
        ),
        (
            "duplicate_target",
            r#"
[build.native.duplicate_target]
run = ["true"]
targets = ["macos", "macos"]
outputs = { macos = ["liba.dylib"] }
"#,
            "[build.native.duplicate_target]",
        ),
    ];

    for (label, toml, expected_table) in cases {
        let error = ProjectManifest::from_toml(&with_engine_packages(toml))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected_table), "{label}: {error}");
    }
}

#[test]
fn native_build_step_rejects_invalid_outputs_with_table_path() {
    let cases = [
        (
            "missing_target_outputs",
            r#"
[build.native.missing_out]
run = ["true"]
targets = ["macos", "ios"]
outputs = { macos = ["liba.dylib"] }
"#,
            "[build.native.missing_out.outputs]",
        ),
        (
            "undeclared_output_target",
            r#"
[build.native.extra_out]
run = ["true"]
targets = ["macos"]
outputs = { macos = ["liba.dylib"], linux = ["liba.so"] }
"#,
            "[build.native.extra_out.outputs.linux]",
        ),
        (
            "empty_target_output_list",
            r#"
[build.native.empty_list]
run = ["true"]
targets = ["macos"]
outputs = { macos = [] }
"#,
            "[build.native.empty_list.outputs.macos]",
        ),
        (
            "absolute_output",
            r#"
[build.native.abs_out]
run = ["true"]
targets = ["macos"]
outputs = { macos = ["/tmp/liba.dylib"] }
"#,
            "[build.native.abs_out.outputs.macos]",
        ),
        (
            "windows_drive_output",
            r#"
[build.native.drive_out]
run = ["true"]
targets = ["windows"]
outputs = { windows = ["C:/a.dll"] }
"#,
            "[build.native.drive_out.outputs.windows]",
        ),
        (
            "parent_escape_output",
            r#"
[build.native.escape_out]
run = ["true"]
targets = ["macos"]
outputs = { macos = ["../liba.dylib"] }
"#,
            "[build.native.escape_out.outputs.macos]",
        ),
        (
            "dot_only_output",
            r#"
[build.native.dot_out]
run = ["true"]
targets = ["macos"]
outputs = { macos = ["."] }
"#,
            "[build.native.dot_out.outputs.macos]",
        ),
        (
            "duplicate_output",
            r#"
[build.native.dup_out]
run = ["true"]
targets = ["macos"]
outputs = { macos = ["liba.dylib", "./liba.dylib"] }
"#,
            "[build.native.dup_out.outputs.macos]",
        ),
    ];

    for (label, toml, expected_table) in cases {
        let error = ProjectManifest::from_toml(&with_engine_packages(toml))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected_table), "{label}: {error}");
    }
}
