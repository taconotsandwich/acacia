use std::ffi::OsStr;

use acacia_engine_identity::{ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE};

use super::*;

fn identity_env(command: &Command) -> Option<Option<&OsStr>> {
    command
        .get_envs()
        .find(|(name, _)| *name == OsStr::new(ENGINE_IDENTITY_ENV))
        .map(|(_, value)| value)
}

#[test]
fn a_workspace_without_the_identity_package_gets_no_identity() {
    let root = tempfile::tempdir().unwrap();
    let mut command = Command::new("cargo");
    hand_engine_identity(&mut command, root.path()).unwrap();
    assert_eq!(identity_env(&command), None);
}

#[test]
fn the_checkout_identity_reaches_cargo_mutants() {
    let root = tempfile::tempdir().unwrap();
    let package = root.path().join("crates/acacia-engine-identity");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("Cargo.toml"), "").unwrap();
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|path| {
            path.join("crates/acacia-engine-identity/Cargo.toml")
                .is_file()
        })
        .unwrap();
    let identity = capture::from_source(checkout).unwrap();
    capture::write(&root.path().join(ENGINE_IDENTITY_FILE), &identity).unwrap();

    let mut command = Command::new("cargo");
    hand_engine_identity(&mut command, root.path()).unwrap();
    let encoded = serde_json::to_string(&identity).unwrap();
    assert_eq!(identity_env(&command), Some(Some(OsStr::new(&encoded))));
}
