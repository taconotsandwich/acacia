use super::*;

#[test]
fn source_scope_is_exact() {
    for path in [
        "src/lib.rs",
        "Engine.cs",
        "panel.slint",
        "shader.wgsl",
        "api.h",
        "script.sh",
        "justfile",
        "hooks/pre-commit",
    ] {
        assert!(is_source(Path::new(path)), "{path}");
    }
    for path in ["Cargo.toml", "README.md", "asset.json", "shader.spv"] {
        assert!(!is_source(Path::new(path)), "{path}");
    }
}

#[test]
fn only_generated_outputs_are_exempt() {
    for path in GENERATED_EXEMPTIONS {
        assert!(is_exempt(Path::new(path)), "{path}");
    }
    assert!(is_exempt(Path::new("third_party/re_rav1d/src/lib.rs")));
    assert!(!is_exempt(Path::new("crates/acacia-node/src/save.rs")));
    assert!(!is_exempt(Path::new("crates/acacia-video/src/lib.rs")));
    assert!(!is_exempt(Path::new(
        "dotnet/Acacia/Engine/HandWritten.g.cs"
    )));
    assert!(!is_exempt(Path::new("third_party_x/re_rav1d/src/lib.rs")));
}

#[test]
fn line_count_handles_a_missing_final_newline() {
    assert_eq!(line_count("one\ntwo\n"), 2);
    assert_eq!(line_count("one\ntwo"), 2);
    assert_eq!(line_count(""), 0);
}

#[test]
fn legacy_table_is_path_sorted_and_over_cap() {
    for pair in LEGACY_OVER_CAP.windows(2) {
        assert!(
            Path::new(pair[0].0) < Path::new(pair[1].0),
            "{} must sort before {}",
            pair[0].0,
            pair[1].0
        );
    }
    for (path, recorded) in LEGACY_OVER_CAP {
        assert!(*recorded > LINE_CAP, "{path} is not actually over the cap");
    }
}

#[test]
fn non_listed_file_over_cap_fails() {
    let path = Path::new("crates/acacia-node/src/save.rs");
    assert_eq!(classify(path, LINE_CAP + 1), Verdict::OverCap);
    assert_eq!(classify(path, LINE_CAP), Verdict::Ok);
}

#[test]
fn listed_file_at_recorded_count_passes() {
    let (path, recorded) = LEGACY_OVER_CAP[0];
    assert_eq!(classify(Path::new(path), recorded), Verdict::Ok);
}

#[test]
fn listed_file_above_recorded_count_fails() {
    let (path, recorded) = LEGACY_OVER_CAP[0];
    assert_eq!(
        classify(Path::new(path), recorded + 1),
        Verdict::LegacyDrifted { recorded }
    );
}

#[test]
fn listed_file_below_recorded_count_fails() {
    let (path, recorded) = LEGACY_OVER_CAP
        .iter()
        .copied()
        .find(|(_, recorded)| *recorded > LINE_CAP + 1)
        .expect("fixture must stay above the cap");
    assert_eq!(
        classify(Path::new(path), recorded - 1),
        Verdict::LegacyDrifted { recorded }
    );
}

#[test]
fn listed_file_within_cap_demands_entry_removal() {
    let (path, _) = LEGACY_OVER_CAP[0];
    assert_eq!(classify(Path::new(path), LINE_CAP), Verdict::LegacyConforms);
    assert_eq!(
        classify(Path::new(path), LINE_CAP - 100),
        Verdict::LegacyConforms
    );
}

#[test]
fn missing_legacy_file_is_reported_as_stale() {
    let mut seen = vec![true; LEGACY_OVER_CAP.len()];
    seen[0] = false;
    assert_eq!(stale_entries(&seen), vec![LEGACY_OVER_CAP[0].0]);
    assert!(stale_entries(&vec![true; LEGACY_OVER_CAP.len()]).is_empty());
}
