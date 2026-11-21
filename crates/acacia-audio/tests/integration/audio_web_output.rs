use super::audio_web as shared;

#[path = "../../examples/web_audio/output.rs"]
mod workload;

#[test]
#[ignore = "builds browser output fixtures and drives pinned Chrome for Testing"]
fn web_audio_output_preserves_context_and_pcm_state() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("resolve the workspace root");
    let destination = root
        .join("target/acacia-dev/audio-web-output-check")
        .join(std::process::id().to_string());
    workload::prepare(&root, &destination);
    workload::execute(&root, &destination, false);
}
