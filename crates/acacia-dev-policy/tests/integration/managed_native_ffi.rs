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
             acacia-runtime/acacia-http-server,acacia-runtime/test-fixtures,acacia-runtime/authoring",
        ),
        (
            vec!["--network"],
            "managed-network-ffi",
            false,
            "acacia-runtime/server,acacia-runtime/scripting,acacia-runtime/scripting-rs,\
             acacia-runtime/acacia-networking,acacia-runtime/acacia-http-server,\
             acacia-runtime/dimension-2d,acacia-runtime/dimension-3d,acacia-runtime/parallel,\
             acacia-runtime/test-fixtures",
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

#[test]
fn managed_editor_ffi_stages_editor_library_and_clears_build_target() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let scripts = root.join(".config/just");
    let bin = root.join("bin");
    fs::create_dir_all(&scripts).unwrap();
    fs::create_dir(&bin).unwrap();
    for name in ["managed-editor-ffi", "require-produced"] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../.config/just")
                .join(name),
            scripts.join(name),
        )
        .unwrap();
    }
    let cargo = bin.join("cargo");
    fs::write(
        &cargo,
        r#"#!/usr/bin/env bash
set -eu
if [ -n "${CARGO_BUILD_TARGET+x}" ]; then
    echo "CARGO_BUILD_TARGET was not cleared: $CARGO_BUILD_TARGET" >&2
    exit 1
fi
features=
while [ "$#" -gt 0 ]; do
    case "$1" in
    --features) features=$2; shift ;;
    esac
    shift
done
printf '%s\n' "$features" >"$ACACIA_FAKE_FEATURES_LOG"
artifact=$ACACIA_FAKE_OUTPUT/$ACACIA_FAKE_FILENAME
mkdir -p "$ACACIA_FAKE_OUTPUT"
printf 'editor fixture' >"$artifact"
jq --binary -nc --arg path "$artifact" \
    '{reason:"compiler-artifact",target:{name:"acacia_editor",kind:["cdylib"]},profile:{test:false},filenames:[$path]}'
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
    let features_log = root.join("editor-features.txt");
    let startup = root.join("startup.sh");
    for (uname, filename) in [
        ("Linux", "libacacia_editor.so"),
        ("Darwin", "libacacia_editor.dylib"),
        ("MINGW64_NT-10.0", "acacia_editor.dll"),
    ] {
        fs::write(&startup, format!("uname() {{ printf '{uname}\\n'; }}\n")).unwrap();
        let _ = fs::remove_file(&features_log);
        let result = bash_command()
            .arg(scripts.join("managed-editor-ffi").to_string_lossy().replace('\\', "/"))
            .env("PATH", &path)
            .env("CARGO_BUILD_TARGET", "wasm32-unknown-unknown")
            .env("BASH_ENV", startup.to_string_lossy().replace('\\', "/"))
            .env("ACACIA_FAKE_FILENAME", filename)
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
        assert!(
            result.status.success(),
            "{uname}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            fs::read_to_string(&features_log).unwrap().trim(),
            "editor-package-acacia-terrain2d,editor-package-acacia-tilemap3d,import-worker-fixtures"
        );
        let staged = root.join("target/acacia-dev/managed-editor-ffi").join(filename);
        assert_eq!(fs::read(staged).unwrap(), b"editor fixture");
    }
}
