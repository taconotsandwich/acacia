use super::*;
use crate::bundle_test_paths::{bundle_paths, project_manifest, write_linked_executable};
use crate::platform::TargetPlatform;

fn game_paths(project: &std::path::Path, output: &std::path::Path) -> crate::build::BuildPaths {
    bundle_paths(project, TargetPlatform::Windows, "game", output)
}

fn bundle_game(
    project: &std::path::Path,
    output: &std::path::Path,
    deadline: Option<std::time::Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), BuildError> {
    super::super::bundle_windows(
        &game_paths(project, output),
        &project_manifest(project),
        deadline,
        canceled,
    )
}

fn write_game(project: &std::path::Path, output: &std::path::Path, contents: impl AsRef<[u8]>) {
    write_linked_executable(&game_paths(project, output), contents);
}

#[test]
#[ignore = "requires the MinGW-w64 x64 cross compiler and objdump"]
fn windows_bundle_stages_cpp_runtime_dependency_closure() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("game.cpp");
    let bundle = temp.path().join("bundle");
    std::fs::create_dir(&bundle).unwrap();
    std::fs::write(
        &source,
        "#include <iostream>\n#include <string>\nint main() { std::cout << std::string(100, 'x'); }\n",
    )
    .unwrap();
    let executable = bundle.join("game.exe");
    let compiler = resolve_mingw_tool("x86_64-w64-mingw32-g++").unwrap();
    let output = Command::new(compiler)
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    stage_mingw_runtime(&bundle, None, &|| false).unwrap();
    assert!(bundle.join("libstdc++-6.dll").is_file());

    let objdump = resolve_mingw_tool("x86_64-w64-mingw32-objdump").unwrap();
    let mut pending = VecDeque::from([executable]);
    let mut visited = HashSet::new();
    while let Some(binary) = pending.pop_front() {
        // Independently audit the staged closure with binutils.
        let output = tool_output(&objdump, &["-p".as_ref(), binary.as_os_str()], None, &|| false).unwrap();
        for name in output.lines().filter_map(|line| line.trim().strip_prefix("DLL Name: ")) {
            if !["libstdc++-", "libgcc_s_", "libwinpthread-"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
            {
                continue;
            }
            let dependency = bundle.join(name);
            assert!(dependency.is_file(), "{} needs {name}", binary.display());
            if visited.insert(name.to_owned()) {
                pending.push_back(dependency);
            }
        }
    }
}

#[test]
fn runtime_dlls_are_found_where_cross_and_native_toolchains_keep_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let gcc = root.join("bin/gcc.exe");
    let archive = root.join("target/lib/libmingw32.a");
    for dll in [
        "target/lib/in_lib.dll",
        "target/bin/in_target_bin.dll",
        "bin/beside_gcc.dll",
    ] {
        std::fs::create_dir_all(root.join(dll).parent().unwrap()).unwrap();
        std::fs::write(root.join(dll), dll).unwrap();
    }

    for (name, place) in [
        ("in_lib.dll", "target/lib/in_lib.dll"),
        ("in_target_bin.dll", "target/bin/in_target_bin.dll"),
        ("beside_gcc.dll", "bin/beside_gcc.dll"),
    ] {
        let found = installed_runtime_dll(&gcc, &archive, name).unwrap();
        assert_eq!(std::fs::read_to_string(found).unwrap(), place);
    }
    assert_eq!(installed_runtime_dll(&gcc, &archive, "absent.dll"), None);
}

#[test]
fn windows_imports_include_pe32_pe64_and_delay_loads() {
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("game.dll");
    for is_64 in [false, true] {
        std::fs::write(&binary, pe_fixture(is_64, "libstdc++-6.dll", "libwinpthread-1.dll")).unwrap();
        assert_eq!(
            imported_runtime_dlls(&binary).unwrap(),
            ["libstdc++-6.dll", "libwinpthread-1.dll"]
        );
    }
}

#[test]
fn windows_bundle_without_mingw_imports_needs_no_tools() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("output");
    let binary = pe_fixture(true, "KERNEL32.dll", "USER32.dll");
    write_game(temp.path(), &output, &binary);
    bundle_game(temp.path(), &output, None, &|| false).unwrap();
    assert_eq!(std::fs::read(output.join("game/game.exe")).unwrap(), binary);
    assert_eq!(std::fs::read_dir(output.join("game")).unwrap().count(), 1);
}

#[test]
fn windows_bundle_failure_preserves_previous_bundle() {
    use acacia_process_supervisor::ProcessRunErrorKind;

    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("output");
    let previous = output.join("game/previous");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();
    write_game(temp.path(), &output, b"MZmalformed");
    let error = bundle_game(temp.path(), &output, None, &|| false).unwrap_err();
    assert!(matches!(error, BuildError::IO(_)));

    write_game(temp.path(), &output, pe_fixture(true, "KERNEL32.dll", "USER32.dll"));
    let error = bundle_game(temp.path(), &output, None, &|| {
        // Cancel only after the transactional staging directory exists.
        std::fs::read_dir(&output).unwrap().count() > 1
    })
    .unwrap_err();
    assert!(matches!(error, BuildError::Process(ref error) if error.kind == ProcessRunErrorKind::Canceled));
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
    assert_eq!(std::fs::read_dir(output).unwrap().count(), 1);
}

#[test]
fn windows_bundle_cancellation_precedes_input_access() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("output");
    let error = bundle_game(temp.path(), &output, None, &|| true).unwrap_err();
    assert!(
        matches!(error, BuildError::Process(ref error) if error.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled)
    );
    assert!(!output.exists());
}

#[cfg(unix)]
#[test]
fn windows_runtime_lookup_deadline_stops_child_processes() {
    use std::time::Duration;

    let temp = tempfile::tempdir().unwrap();
    let gcc = temp.path().join("gcc");
    let running = temp.path().join("running");
    acacia_process_supervisor::write_executable(
        &gcc,
        format!(
            "#!/bin/sh\nprintf 'tool entered\\n'\nsleep 30 &\n: > '{}'\nwait\n",
            running.display()
        )
        .as_bytes(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    let enforced = std::sync::Mutex::new(deadline);
    let error = runtime_dll_path(&gcc, "libstdc++-6.dll", Some(deadline), &|| {
        // The first exec of a new script can stall past the deadline under
        // load. Hold a due deadline until the tool has printed and started its
        // background child, so the deadline always stops a running tree.
        while Instant::now() >= deadline && !running.exists() && Instant::now() < deadline + Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
        }
        *enforced.lock().unwrap() = Instant::now();
        false
    })
    .unwrap_err();
    let BuildError::Process(error) = error else {
        panic!("expected process error");
    };
    assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
    assert!(error.cleanup_complete);
    assert!(String::from_utf8_lossy(&error.stdout).contains("tool entered"));
    // Promptness counts from enforcement, not from a startup the test held.
    assert!(enforced.lock().unwrap().elapsed() < Duration::from_secs(10));
}

#[test]
fn windows_runtime_imports_reject_paths() {
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("game.exe");
    std::fs::write(&binary, pe_fixture(true, "libstdc++-bad/escape.dll", "KERNEL32.dll")).unwrap();
    assert_eq!(
        imported_runtime_dlls(&binary).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn windows_bundle_attempts_to_stage_missing_mingw_runtime_dependency() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("output");
    write_game(
        temp.path(),
        &output,
        pe_fixture(true, "libstdc++-missing-fixture.dll", "KERNEL32.dll"),
    );
    assert!(bundle_game(temp.path(), &output, None, &|| false).is_err());
}

// Minimal PE image with one .idata section, one ordinary library and one
// delay-loaded library. Both descriptors are followed by a null terminator.
fn pe_fixture(is_64: bool, ordinary: &str, delayed: &str) -> Vec<u8> {
    fn u16_at(data: &mut [u8], offset: usize, value: u16) {
        data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    fn u32_at(data: &mut [u8], offset: usize, value: u32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let mut data = vec![0; 0x400];
    data[..2].copy_from_slice(b"MZ");
    u32_at(&mut data, 0x3c, 0x80);
    data[0x80..0x84].copy_from_slice(b"PE\0\0");
    u16_at(&mut data, 0x84, if is_64 { 0x8664 } else { 0x14c });
    u16_at(&mut data, 0x86, 1);
    let optional_size = if is_64 { 240 } else { 224 };
    u16_at(&mut data, 0x94, optional_size as u16);
    u16_at(&mut data, 0x98, if is_64 { 0x20b } else { 0x10b });
    let directories = 0x98 + if is_64 { 112 } else { 96 };
    u32_at(&mut data, directories - 4, 16);
    u32_at(&mut data, directories + 8, 0x1000);
    u32_at(&mut data, directories + 12, 40);
    u32_at(&mut data, directories + 13 * 8, 0x1040);
    u32_at(&mut data, directories + 13 * 8 + 4, 64);
    let section = 0x98 + optional_size;
    data[section..section + 6].copy_from_slice(b".idata");
    u32_at(&mut data, section + 8, 0x200);
    u32_at(&mut data, section + 12, 0x1000);
    u32_at(&mut data, section + 16, 0x200);
    u32_at(&mut data, section + 20, 0x200);
    u32_at(&mut data, 0x200 + 12, 0x1080);
    u32_at(&mut data, 0x240, 1);
    u32_at(&mut data, 0x244, 0x10c0);
    data[0x280..0x280 + ordinary.len()].copy_from_slice(ordinary.as_bytes());
    data[0x2c0..0x2c0 + delayed.len()].copy_from_slice(delayed.as_bytes());
    data
}
