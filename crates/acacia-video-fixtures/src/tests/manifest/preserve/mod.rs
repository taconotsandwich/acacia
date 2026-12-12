use super::*;

#[test]
fn declined_entry_is_retained_only_after_its_hash_is_verified() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-video/src/decode/fixtures");
    let source = fs::read_to_string(directory.join(MANIFEST_FILE)).expect("read checked-in fixture manifest");
    let manifest: Value = serde_json::from_str(&source).expect("parse fixture manifest");
    check_schema(&manifest).expect("the checked-in manifest is at the current version");

    let preserved = preserve_absent_entries(&directory, &manifest, "author_media", ["author/h264_aac.mp4"])
        .expect("verify and retain declined fixture provenance");

    assert_eq!(preserved.len(), 1);
    assert_eq!(preserved[0]["file"].as_str(), Some("author/h264_aac.mp4"));
}

#[test]
fn a_manifest_at_another_version_is_refused() {
    let unsupported = MANIFEST_SCHEMA + 1;
    assert_eq!(
        check_schema(&serde_json::json!({ "schema": unsupported })),
        Err(format!(
            "fixture manifest: unsupported version {unsupported}; expected {MANIFEST_SCHEMA}"
        ))
    );
    assert_eq!(
        check_schema(&serde_json::json!({})),
        Err("fixture manifest: version is missing".to_owned())
    );
}

#[test]
fn load_preserves_absent_author_media_when_runtime_fixtures_all_succeeded() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-video/src/decode/fixtures");
    let spec = crate::author_media_spec::author_media_specs()
        .into_iter()
        .find(|spec| spec.file == "author/h264_aac.mp4")
        .expect("author/h264_aac.mp4 spec exists");
    let generated = GeneratedFixtures {
        fixtures: Vec::new(),
        absent: Vec::new(),
    };
    let author_media = GeneratedAuthorMedia {
        fixtures: Vec::new(),
        absent: vec![crate::author::AbsentAuthorFixture {
            spec,
            reason: "missing encoder".to_owned(),
            missing_capabilities: Vec::new(),
        }],
    };

    let preserved =
        PreservedEntries::load(&directory, &generated, &author_media).expect("load preserved author media entries");

    assert!(preserved.fixtures.is_empty());
    assert_eq!(preserved.author_media.len(), 1);
    assert_eq!(preserved.author_media[0]["file"].as_str(), Some("author/h264_aac.mp4"));
}
