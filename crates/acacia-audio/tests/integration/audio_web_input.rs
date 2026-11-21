use super::audio_web as shared;

#[path = "../../examples/web_audio/input.rs"]
mod workload;

#[test]
#[ignore = "builds browser input fixtures and drives pinned Chrome for Testing"]
fn web_capture_preserves_pcm_permissions_and_lifecycle() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("resolve the workspace root");
    let destination = root
        .join("target/acacia-dev/audio-web-input-check")
        .join(std::process::id().to_string());
    workload::prepare(&root, &destination);
    workload::execute(&root, &destination, false);
}
