#[test]
fn browser_producer_keeps_failed_borrows_until_explicit_release() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("glue.mjs"),
        r#"export function initSync() {
  return { __tls_base: { value: 16 }, __stack_alloc: { value: 1024 } };
}
export function release_audio_thread() { globalThis.referencesReleased++; }
export function run_audio_producer_thread() { throw new Error("pump failed"); }
"#,
    )
    .unwrap();
    std::fs::write(
        directory.path().join("bridge.mjs"),
        r#"export function installAcaciaAudioProcessorHost(memory, managed) {
  if (!memory || managed.token !== 321) throw new Error("invalid managed host");
  globalThis.hostInstalled = true;
  return () => {
    if (globalThis.referencesReleased !== 1) throw new Error("host released before Rust references");
    globalThis.hostReleased = true;
  };
}
"#,
    )
    .unwrap();
    let path = directory.path().join("producer.mjs");
    std::fs::write(&path, include_str!("worker_web.mjs")).unwrap();
    let worker_source = concat!(env!("CARGO_MANIFEST_DIR"), "/src/output/worker/shared.js");
    run_bridge_test(&path, worker_source);
}

#[test]
fn worklet_waits_for_the_producer_and_releases_its_thread_on_the_document() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("worklet.mjs");
    std::fs::write(&path, include_str!("worklet_web.mjs")).unwrap();
    run_bridge_test(
        &path,
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/output/web_stream/worklet.js"
        ),
    );
}

fn run_bridge_test(path: &std::path::Path, worker_source: &str) {
    let output = std::process::Command::new("bun")
        .arg(path)
        .arg(worker_source)
        .output()
        .or_else(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                std::process::Command::new("node")
                    .arg(path)
                    .arg(worker_source)
                    .output()
            } else {
                Err(error)
            }
        })
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
