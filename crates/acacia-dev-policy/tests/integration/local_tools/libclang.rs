//! libclang installs from the LLVM release as its library and builtin
//! headers alone.

use super::*;

/// Every path under `dir`, relative to it, with links listed as such.
fn tree(dir: &Path) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_symlink() {
                paths.insert(format!("{relative} -> {}", fs::read_link(&path).unwrap().display()));
            } else if path.is_dir() {
                pending.push(path);
            } else {
                paths.insert(relative);
            }
        }
    }
    paths
}

#[test]
fn libclang_installs_only_the_library_and_its_builtin_headers() {
    for (host, platform) in [("linux-x64", "Linux-X64"), ("linux-arm64", "Linux-ARM64")] {
        let fixture = Fixture::new();
        assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=libclang"]));
        let prefix = fixture.path("local/libclang/1.0.0");
        let link = match cfg!(unix) {
            true => "lib/libclang.so -> libclang.so.1.0.0",
            false => "lib/libclang.so",
        };
        assert_eq!(
            tree(&prefix),
            BTreeSet::from([
                ".acacia-local".to_owned(),
                link.to_owned(),
                "lib/libclang.so.1.0.0".to_owned(),
                "lib/clang/1/include/stddef.h".to_owned(),
            ]),
            "{host}"
        );
        assert_eq!(
            fs::read_to_string(prefix.join("lib/libclang.so")).unwrap(),
            format!("LLVM-1.0.0-{platform}/lib/libclang.so.1.0.0")
        );
        assert_eq!(
            fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
            format!(
                "libclang 1.0.0\n{host}\nSHA256={}\nentries=lib/libclang.so* lib/clang/1/include\n",
                fixture.digest("sha256", &format!("LLVM-1.0.0-{platform}.tar.xz"))
            )
        );
        assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
        let check = ["-DACACIA_LOCAL_TOOLS=libclang", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
        assert_success(&fixture.run(host, &check));

        // A receipt alone does not make the library present: on Unix the
        // link dangles once the versioned library is gone.
        fs::remove_file(prefix.join("lib/libclang.so.1.0.0")).unwrap();
        if !cfg!(unix) {
            fs::remove_file(prefix.join("lib/libclang.so")).unwrap();
        }
        let stale = fixture.run(host, &check);
        assert_eq!(stale.status.code(), Some(1), "{host}");
        assert!(
            stderr(&stale).contains("libclang 1.0.0: missing or stale"),
            "{}",
            stderr(&stale)
        );
    }
}

#[test]
fn libclang_check_names_the_missing_library_and_creates_nothing() {
    let fixture = Fixture::new();
    for host in ["linux-x64", "linux-arm64"] {
        let output = fixture.run(host, &["-DACACIA_LOCAL_TOOLS=libclang", "-DACACIA_LOCAL_CHECK_ONLY=ON"]);
        assert_eq!(output.status.code(), Some(1), "{host}");
        assert!(
            stderr(&output).contains("libclang 1.0.0: missing or stale"),
            "{}",
            stderr(&output)
        );
        assert!(!fixture.path("local").exists());
    }
}
