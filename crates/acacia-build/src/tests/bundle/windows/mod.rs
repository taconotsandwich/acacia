use super::*;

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
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    stage_mingw_runtime(&bundle).unwrap();
    assert!(bundle.join("libstdc++-6.dll").is_file());

    let objdump = resolve_mingw_tool("x86_64-w64-mingw32-objdump").unwrap();
    let mut pending = VecDeque::from([executable]);
    let mut visited = HashSet::new();
    while let Some(binary) = pending.pop_front() {
        for name in imported_runtime_dlls(&objdump, &binary).unwrap() {
            let dependency = bundle.join(&name);
            assert!(dependency.is_file(), "{} needs {name}", binary.display());
            if visited.insert(name) {
                pending.push_back(dependency);
            }
        }
    }
}
