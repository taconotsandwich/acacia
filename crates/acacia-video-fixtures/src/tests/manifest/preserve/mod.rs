use super::*;

#[test]
fn declined_entry_is_retained_only_after_its_hash_is_verified() {
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-video/src/decode/fixtures");
    let source = fs::read_to_string(directory.join(MANIFEST_FILE))
        .expect("read checked-in fixture manifest");
    let manifest: Value = serde_json::from_str(&source).expect("parse fixture manifest");

    let preserved = preserve_absent_entries(
        &directory,
        &manifest,
        "author_media",
        ["author/h264_aac.mp4"],
    )
    .expect("verify and retain declined fixture provenance");

    assert_eq!(preserved.len(), 1);
    assert_eq!(preserved[0]["file"].as_str(), Some("author/h264_aac.mp4"));
}
