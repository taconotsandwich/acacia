
use super::*;

#[test]
fn producer_capture_hosts_exact_files_and_detects_source_mutation() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    fs::create_dir(&workspace).unwrap();
    let package = root.path().join("probe.apk");
    let executable = root.path().join("probe-runtime.so");
    fs::write(&package, b"package bytes").unwrap();
    fs::write(&executable, b"executable bytes").unwrap();
    let package = package.canonicalize().unwrap();
    let executable = executable.canonicalize().unwrap();

    let artifacts =
        TargetRuntimeArtifacts::capture_and_host(&workspace, &package, &executable).unwrap();
    artifacts.validate_unchanged().unwrap();
    assert_eq!(
        artifacts.package_input().unwrap().identity,
        *artifacts.package_identity()
    );
    assert_eq!(
        artifacts.executable_input().unwrap().identity,
        *artifacts.executable_identity()
    );

    fs::write(&package, b"changed bytes").unwrap();
    let error = artifacts.validate_unchanged().unwrap_err();
    assert!(error.contains("retained target-runtime package"));
    assert!(error.contains("changed"));

    fs::write(&package, b"package bytes").unwrap();
    let hosted = PathBuf::from(artifacts.executable_input().unwrap().path);
    fs::write(hosted, b"changed hosted executable").unwrap();
    let error = artifacts.validate_unchanged().unwrap_err();
    assert!(error.contains("hosted target-runtime executable"));
    assert!(error.contains("differs"));
}
