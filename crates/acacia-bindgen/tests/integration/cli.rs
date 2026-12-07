use std::process::Command;

#[test]
fn cli_generates_timeline_files_from_explicit_input() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("timeline.toml");
    let out = temp.path().join("generated");
    std::fs::write(
        &input,
        concat!(
            "[timeline]\n",
            "namespace = \"Acacia.Engine.Timeline\"\n",
            "[[track_types]]\n",
            "name = \"Activation\"\n",
            "builtin = true\n",
            "binder = \"ActivationBinder\"\n",
        ),
    )
    .unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_acacia-bindgen"))
        .arg("--timeline-input")
        .arg(&input)
        .arg("--timeline-out")
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "acacia-bindgen exited with {status}");
    assert!(out.join("TrackTypeIds.g.cs").is_file());
    assert!(out.join("TrackBinders.g.cs").is_file());
    assert!(out.join("TimelineValidator.g.cs").is_file());
}
