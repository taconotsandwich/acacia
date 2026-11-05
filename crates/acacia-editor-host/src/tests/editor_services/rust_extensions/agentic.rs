use super::*;
use acacia_editor_rs::{EditorHostCallback, LoadedEditorImage};

unsafe extern "C" fn unused_host(
    _input: *const u8,
    _length: i32,
    _output: *mut u8,
    _capacity: i32,
) -> i32 {
    -1
}

#[test]
fn async_rust_image_cancels_and_unloads() {
    let fixture = Fixture::new();
    std::fs::write(
        &fixture.source,
        r#"
use acacia_editor_rs::agentic::agentic_tool;
#[agentic_tool("fixture.pending")]
async fn pending() {
    std::future::pending::<()>().await;
}
"#,
    )
    .unwrap();
    let built = fixture.build();
    // SAFETY: This test just built the generated editor-only plugin image.
    let image = unsafe { LoadedEditorImage::load(&built.library) }.unwrap();
    // SAFETY: unused_host implements the exchange by refusing every call, and
    // remains in the host binary.
    let callback = unsafe { EditorHostCallback::new(unused_host) };
    image
        .call(
            "initialize",
            serde_json::json!({"state":null}),
            Some(callback),
        )
        .unwrap();
    let result = image
        .call(
            "agenticStart",
            serde_json::json!({"id":"pending", "call":{"operation":"fixture.pending"}}),
            None,
        )
        .unwrap();
    assert_eq!(result["status"], "pending");
    let cancelled = image
        .call("agenticCancel", serde_json::json!({"id":"pending"}), None)
        .unwrap();
    assert_eq!(cancelled["outcome"]["error"]["code"], "cancelled");
    drop(image);
    #[cfg(target_os = "linux")]
    assert!(
        !std::fs::read_to_string("/proc/self/maps")
            .unwrap()
            .contains(built.library.to_str().unwrap())
    );
}
