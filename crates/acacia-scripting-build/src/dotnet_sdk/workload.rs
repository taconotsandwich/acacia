use std::fs::OpenOptions;

use super::{run_bounded, write_file_atomically, DotnetSdk, DotnetSdkError};

pub(super) const WASM_TOOLS_MARKER: &str = ".acacia-dotnet-workload-wasm-tools-complete";

pub(crate) fn ensure_wasm_tools(sdk: &DotnetSdk) -> Result<(), DotnetSdkError> {
    let identity_dir = sdk.root().parent().ok_or_else(|| {
        DotnetSdkError::InvalidInstall(format!(
            "private SDK root has no identity directory: {}",
            sdk.root().display()
        ))
    })?;
    let lock_path = identity_dir.join("install.lock");
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|source| DotnetSdkError::io("open workload install lock", &lock_path, source))?;
    lock.lock()
        .map_err(|source| DotnetSdkError::io("lock workload install", &lock_path, source))?;

    let marker_path = sdk.root().join(WASM_TOOLS_MARKER);
    let marker = format!(
        "schema=1\nsdk_version={}\nworkload=wasm-tools\n",
        sdk.version()
    );
    if std::fs::read(&marker_path).ok().as_deref() == Some(marker.as_bytes()) {
        return Ok(());
    }

    let mut command = sdk.command_in(sdk.root());
    command.args([
        "workload",
        "install",
        "wasm-tools",
        "--skip-manifest-update",
    ]);
    let output = run_bounded(&mut command).map_err(|source| {
        DotnetSdkError::io("start pinned wasm-tools install", sdk.executable(), source)
    })?;
    if !output.status.success() {
        return Err(DotnetSdkError::WorkloadFailed {
            status: output.status.to_string(),
            detail: format!(
                "stdout:\n{}\nstderr:\n{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
                if output.truncated {
                    "\n(output truncated)"
                } else {
                    ""
                }
            ),
        });
    }
    write_file_atomically(&marker_path, marker.as_bytes(), ".acacia-wasm-tools-marker")
}
