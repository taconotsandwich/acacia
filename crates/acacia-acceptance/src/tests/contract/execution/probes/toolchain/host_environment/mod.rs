
use std::ffi::OsStr;

use super::*;

#[test]
fn probe_environment_removes_loader_and_shell_injection() {
    let mut command = Command::new("tool");
    command
        .env("LD_PRELOAD", "/hostile")
        .env("DYLD_INSERT_LIBRARIES", "/hostile")
        .env("BASH_ENV", "/hostile")
        .env("ENV", "/hostile");
    prepare_host_tool_command(&mut command).unwrap();
    let environment = command
        .get_envs()
        .map(|(name, value)| (name.to_os_string(), value.map(ToOwned::to_owned)))
        .collect::<std::collections::BTreeMap<_, _>>();
    for variable in ["LD_PRELOAD", "DYLD_INSERT_LIBRARIES", "BASH_ENV", "ENV"] {
        assert!(!environment.contains_key(OsStr::new(variable)));
    }
    let path = environment
        .get(OsStr::new("PATH"))
        .and_then(Option::as_deref)
        .unwrap();
    assert_eq!(
        std::env::split_paths(path).collect::<Vec<_>>(),
        system_command_directories()
    );
}
