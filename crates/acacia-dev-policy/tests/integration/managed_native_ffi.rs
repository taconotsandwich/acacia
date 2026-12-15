use std::{env, fs, path::Path};

use super::line_endings::bash_command;

#[test]
fn windows_managed_libraries_are_staged_with_dll_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let scripts = root.join(".config/just");
    let bin = root.join("bin");
    fs::create_dir_all(&scripts).unwrap();
    fs::create_dir(&bin).unwrap();
    for name in ["managed-native-ffi", "require-produced"] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../.config/just")
                .join(name),
            scripts.join(name),
        )
        .unwrap();
    }
    let startup = root.join("startup.sh");
    fs::write(&startup, "uname() { printf 'MINGW64_NT-10.0\\n'; }\n").unwrap();
    let cargo = bin.join("cargo");
    fs::write(
        &cargo,
        r#"#!/usr/bin/env bash
set -eu
if [ "${1-}" = run ]; then
    printf 'runtime_cargo_features=acacia-core,acacia-persistence,acacia-graph\n'
    exit 0
fi
target=
features=
while [ "$#" -gt 0 ]; do
    case "$1" in
    -p) target=${2%-cdylib}; shift ;;
    --features) features=$2; shift ;;
    --manifest-path) target=test_plugin; shift ;;
    esac
    shift
done
if [ -n "${ACACIA_FAKE_FEATURES_LOG-}" ] && [ "$target" = acacia-runtime ]; then
    printf '%s\n' "$features" >"$ACACIA_FAKE_FEATURES_LOG"
fi
target=${target//-/_}
artifact=$ACACIA_FAKE_OUTPUT/$target.dll
mkdir -p "$ACACIA_FAKE_OUTPUT"
printf 'native fixture' >"$artifact"
jq --binary -nc --arg target "$target" --arg path "$artifact" \
    '{reason:"compiler-artifact",target:{name:$target,kind:["cdylib"]},profile:{test:false},filenames:[$path]}'
printf '{"reason":"build-finished","success":true}\n'
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for script in [&cargo, &scripts.join("require-produced")] {
            fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let path = env::join_paths(std::iter::once(bin).chain(env::split_paths(&env::var_os("PATH").unwrap()))).unwrap();
    let features_log = root.join("runtime-features.txt");
    for (args, output, plugin, expected_features) in [
        (
            Vec::new(),
            "managed-native-ffi",
            true,
            "acacia-runtime/acacia-core,acacia-runtime/acacia-persistence,acacia-runtime/acacia-graph,\
             acacia-runtime/acacia-http-server,acacia-runtime/test-fixtures",
        ),
        (
            vec!["--network"],
            "managed-network-ffi",
            false,
            "acacia-runtime/server,acacia-runtime/scripting,acacia-runtime/scripting-rs,\
             acacia-runtime/acacia-networking,acacia-runtime/acacia-http-server,\
             acacia-runtime/dimension-2d,acacia-runtime/dimension-3d,acacia-runtime/parallel",
        ),
    ] {
        let _ = fs::remove_file(&features_log);
        let result = bash_command()
            .arg(scripts.join("managed-native-ffi").to_string_lossy().replace('\\', "/"))
            .args(args)
            .env("PATH", &path)
            .env("BASH_ENV", startup.to_string_lossy().replace('\\', "/"))
            .env(
                "ACACIA_FAKE_OUTPUT",
                root.join("artifacts").to_string_lossy().replace('\\', "/"),
            )
            .env(
                "ACACIA_FAKE_FEATURES_LOG",
                features_log.to_string_lossy().replace('\\', "/"),
            )
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert_eq!(fs::read_to_string(&features_log).unwrap().trim(), expected_features);
        let staged = root.join("target/acacia-dev").join(output);
        for name in ["acacia_http_server.dll", "acacia_net.dll", "acacia_runtime.dll"] {
            assert_eq!(fs::read(staged.join(name)).unwrap(), b"native fixture");
        }
        assert_eq!(staged.join("test_plugin.dll").exists(), plugin);
    }
}
