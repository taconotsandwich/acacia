use super::*;
use acacia_asset::RuntimeRole;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    os::unix::fs::PermissionsExt,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

fn fixture() -> (tempfile::TempDir, BuildContext, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[project]\nname = \"wasm-tool-control\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut context = BuildContext::new(
        directory.path(),
        BuildProfile::Dev,
        crate::platform::TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    context.process_deadline = Some(Instant::now() + Duration::from_secs(15));
    let root = context
        .paths
        .cache_dir()
        .join("tools/wasm-bindgen")
        .join(locked_wasm_bindgen_version(&context.engine_source_root).unwrap());
    std::fs::create_dir_all(root.join("bin")).unwrap();
    (directory, context, root)
}

fn tool(root: &Path, source: &str) -> PathBuf {
    let path = root.join("bin").join(wasm_bindgen_binary_name());
    std::fs::write(&path, format!("#!/bin/sh\n{source}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn cached_wasm_tool_generates_bindings_under_the_build_budget() {
    let (directory, context, root) = fixture();
    let version = locked_wasm_bindgen_version(&context.engine_source_root).unwrap();
    tool(
        &root,
        &format!(
            "if [ \"$1\" = --version ]; then echo wasm-bindgen {version}; exit 0; fi\nprintf '%s\\n' \"$@\" > \"$4/invocation\"\ncp \"$7\" \"$4/acacia_runtime_bg.wasm\""
        ),
    );
    let wasm = directory.path().join("project.wasm");
    std::fs::write(&wasm, wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 0)])).unwrap();
    run_wasm_bindgen(&context, &wasm, directory.path()).unwrap();
    let args = std::fs::read_to_string(directory.path().join("invocation")).unwrap();
    assert!(args.starts_with("--target\nweb\n--out-dir\n"));
    assert!(args.contains("--out-name\nacacia_runtime\n"));
    assert!(args.ends_with(&format!("{}\n", wasm.display())));
}

#[test]
fn web_entry_is_validated_after_bindgen_restores_its_name() {
    let (directory, context, root) = fixture();
    let version = locked_wasm_bindgen_version(&context.engine_source_root).unwrap();
    tool(
        &root,
        &format!(
            "if [ \"$1\" = --version ]; then echo wasm-bindgen {version}; exit 0; fi\ncp \"$4/generated.wasm\" \"$4/acacia_runtime_bg.wasm\""
        ),
    );
    let wasm = directory.path().join("project.wasm");
    std::fs::write(
        &wasm,
        wasm_with_exports(&[("acacia_runtime_run_web_1a0a0c20b3e9ef1c", 0)]),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("generated.wasm"),
        wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 0)]),
    )
    .unwrap();

    run_wasm_bindgen(&context, &wasm, directory.path()).unwrap();

    // An input export cannot mask a missing entry in the generated artifact.
    std::fs::write(&wasm, wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 0)])).unwrap();
    std::fs::write(
        directory.path().join("generated.wasm"),
        wasm_with_exports(&[("memory", 2)]),
    )
    .unwrap();
    let error = run_wasm_bindgen(&context, &wasm, directory.path()).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Web(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::WebBuildError::MissingWebEntryExport { path, export }
                        if path.ends_with("acacia_runtime_bg.wasm")
                            && *export == REQUIRED_WEB_ENTRY_EXPORT
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn a_hung_wasm_version_probe_reports_deadline_and_descendant_cleanup() {
    let (_directory, mut context, root) = fixture();
    let probe = tool(
        &root,
        "if [ \"$1\" = warm ]; then exit 0; fi\nprintf probing; sleep 30 & wait",
    );
    // The first exec of a new script can stall past the deadline under load.
    // Pay that cost in an untimed warm-up run, so the timed probe starts at
    // once and the deadline always stops a running tree.
    assert!(
        std::process::Command::new(&probe)
            .arg("warm")
            .status()
            .unwrap()
            .success()
    );
    context.process_deadline = Some(Instant::now() + Duration::from_secs(5));
    let error = resolve_wasm_bindgen_cli(&context).unwrap_err();
    let BuildError::Process(error) = error else {
        panic!("lost process failure");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Deadline);
    assert!(error.cleanup_complete, "{error}");
    assert_eq!(error.stdout, b"probing");
    context.process_deadline = Some(Instant::now() + Duration::from_secs(5));
    let lock = lock_wasm_bindgen_install(&context, &root).unwrap();
    drop(lock);
}

#[test]
fn waiting_for_wasm_installation_obeys_deadline_and_cancellation() {
    let (_directory, mut context, root) = fixture();
    let first = lock_wasm_bindgen_install(&context, &root).unwrap();
    context.process_deadline = Some(Instant::now() + Duration::from_millis(40));
    let error = lock_wasm_bindgen_install(&context, &root).unwrap_err();
    let BuildError::Process(error) = error else {
        panic!("lost lock deadline");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Deadline);
    context.process_deadline = Some(Instant::now() + Duration::from_secs(5));
    let canceled = Arc::new(AtomicBool::new(true));
    context.process_cancellation = Some(Arc::clone(&canceled));
    let error = resolve_wasm_bindgen_cli(&context).unwrap_err();
    let BuildError::Process(error) = error else {
        panic!("lost cancellation");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Canceled);
    drop(first);
    canceled.store(false, std::sync::atomic::Ordering::Release);
    lock_wasm_bindgen_install(&context, &root).unwrap();
}
