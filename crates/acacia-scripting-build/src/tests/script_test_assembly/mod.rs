use std::path::Path;
use std::process::ExitStatus;

use super::{ScriptTestAssemblyError, script_test_assembly_paths};

#[cfg(unix)]
fn non_zero_exit_status(code: i32) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    ExitStatus::from_raw(code << 8)
}

#[cfg(windows)]
fn non_zero_exit_status(code: i32) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    ExitStatus::from_raw(code as u32)
}

#[test]
fn script_test_assembly_paths_sit_under_whole_engine_root() {
    let paths = script_test_assembly_paths(Path::new("/workspace/target"));
    assert_eq!(
        paths.output_dir,
        Path::new("/workspace/target/dotnet/bin/ScriptTestAssembly/Release/net10.0")
    );
    assert_eq!(paths.assembly_dll, paths.output_dir.join("ScriptTestAssembly.dll"));
    assert_eq!(
        paths.runtime_config,
        paths.output_dir.join("ScriptTestAssembly.runtimeconfig.json")
    );
    assert_eq!(paths.engine_dll, paths.output_dir.join("Acacia.Engine.dll"));
}

#[test]
fn non_zero_exit_variants_carry_their_typed_exit_status() {
    let build = ScriptTestAssemblyError::BuildNonZeroExit {
        project: Path::new("fixture").to_path_buf(),
        status: non_zero_exit_status(1),
    };
    assert!(matches!(
        build,
        ScriptTestAssemblyError::BuildNonZeroExit { ref project, status }
            if project == Path::new("fixture") && status.code() == Some(1)
    ));

    let metadata = ScriptTestAssemblyError::MetadataNonZeroExit {
        output_dir: Path::new("metadata").to_path_buf(),
        status: non_zero_exit_status(2),
    };
    assert!(matches!(
        metadata,
        ScriptTestAssemblyError::MetadataNonZeroExit { ref output_dir, status }
            if output_dir == Path::new("metadata") && status.code() == Some(2)
    ));

    let missing = ScriptTestAssemblyError::MissingOutput {
        path: Path::new("missing.dll").to_path_buf(),
    };
    assert!(matches!(
        missing,
        ScriptTestAssemblyError::MissingOutput { ref path } if path == Path::new("missing.dll")
    ));
}

#[test]
fn metadata_rejects_a_source_without_a_checkout_or_snapshot_identity() {
    let source = tempfile::tempdir().unwrap();
    let paths = script_test_assembly_paths(source.path());
    let result = super::emit_script_test_metadata(source.path(), &paths, "fixture", true);
    assert!(matches!(
        result,
        Err(ScriptTestAssemblyError::Paths(
            acacia_paths::AcaciaPathError::UnreadableEngineStamp { .. }
        ))
    ));
}
