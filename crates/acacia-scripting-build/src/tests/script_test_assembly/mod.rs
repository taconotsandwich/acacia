use std::path::Path;

use super::{ScriptTestAssemblyError, script_test_assembly_paths};

#[test]
fn script_test_assembly_paths_sit_under_whole_engine_root() {
    let workspace = Path::new("/workspace");
    let paths = script_test_assembly_paths(workspace);
    assert_eq!(
        paths.output_dir,
        Path::new("/workspace/target/dotnet/bin/ScriptTestAssembly/Release/net10.0")
    );
    assert_eq!(
        paths.assembly_dll,
        paths.output_dir.join("ScriptTestAssembly.dll")
    );
    assert_eq!(
        paths.runtime_config,
        paths.output_dir.join("ScriptTestAssembly.runtimeconfig.json")
    );
    assert_eq!(paths.engine_dll, paths.output_dir.join("Acacia.Engine.dll"));
}

#[test]
fn error_messages_name_the_failing_path_and_status() {
    let build = ScriptTestAssemblyError::BuildFailed {
        project: Path::new("fixture").to_path_buf(),
        status: Some(1),
    };
    assert!(build.to_string().contains("fixture"));
    assert!(build.to_string().contains("Some(1)"));

    let missing = ScriptTestAssemblyError::MissingOutput {
        path: Path::new("missing.dll").to_path_buf(),
    };
    assert!(missing.to_string().contains("missing.dll"));
}
