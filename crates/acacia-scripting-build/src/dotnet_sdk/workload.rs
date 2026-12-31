use super::{
    DotnetSdk, DotnetSdkControl, DotnetSdkError,
    install::{self, TemporaryInstall},
    write_file_atomically,
};

pub(super) const WORKLOAD_MARKER_SCHEMA: u32 = 0;
pub(super) const WASM_TOOLS_MARKER: &str = ".acacia-dotnet-workload-wasm-tools-complete";
const WASM_SDK_DIRECTORY: &str = "sdk-wasm";

/// The copy of `sdk` with the workload, made new unless a complete one exists.
/// The copy is put in place first, since the workload's records name the
/// directory it was installed into.
pub(crate) fn ensure_wasm_tools(sdk: &DotnetSdk, control: &DotnetSdkControl) -> Result<DotnetSdk, DotnetSdkError> {
    let _lock = install::lock(&sdk.cache_dir, control)?;
    let root = sdk.cache_dir.join(WASM_SDK_DIRECTORY);
    let executable = root.join(sdk.executable.strip_prefix(&sdk.root).map_err(|_| {
        DotnetSdkError::InvalidInstall(format!(
            "{} is not inside the SDK {}",
            sdk.executable.display(),
            sdk.root.display()
        ))
    })?);
    let wasm = DotnetSdk {
        root,
        executable,
        ..sdk.clone()
    };

    let marker_path = wasm.root.join(WASM_TOOLS_MARKER);
    let marker = format!(
        "schema={WORKLOAD_MARKER_SCHEMA}\nsdk_version={}\nworkload=wasm-tools\n",
        wasm.version
    );
    if std::fs::read(&marker_path).ok().as_deref() == Some(marker.as_bytes()) {
        return Ok(wasm);
    }

    control.check()?;
    install::remove_existing(&wasm.root)?;
    let mut copy = TemporaryInstall::create(&sdk.cache_dir)?;
    acacia_fs::copy_dir_recursive(&sdk.root, copy.path())
        .map_err(|source| DotnetSdkError::io("copy the .NET SDK for wasm-tools", copy.path(), source))?;
    copy.publish(&wasm.root)?;

    let mut command = wasm.command_in(&wasm.root);
    command.args(["workload", "install", "wasm-tools", "--skip-manifest-update"]);
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "install pinned wasm-tools workload",
        control.deadline,
        &|| control.canceled(),
        &[],
    )?;
    if !output.status.success() {
        return Err(DotnetSdkError::WorkloadNonZeroExit {
            status: output.status,
            detail: format!(
                "stdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
            ),
        });
    }
    write_file_atomically(&marker_path, marker.as_bytes(), ".acacia-wasm-tools-marker")?;
    Ok(wasm)
}
