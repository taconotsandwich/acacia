//! clang installs from the libclang-pinned LLVM release as its C/C++ drivers
//! and builtin headers alone, so no other LLVM program lands on the path.

use super::*;

#[test]
fn clang_installs_only_the_driver_and_its_builtin_headers() {
    for (host, platform) in [("linux-x64", "Linux-X64"), ("linux-arm64", "Linux-ARM64")] {
        let fixture = Fixture::new();
        assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=clang"]));
        let prefix = fixture.path("local/clang/1.0.0");
        let link = match cfg!(unix) {
            true => "bin/clang -> clang-1",
            false => "bin/clang",
        };
        let cxx_link = match cfg!(unix) {
            true => "bin/clang++ -> clang",
            false => "bin/clang++",
        };
        assert_eq!(
            tree(&prefix),
            BTreeSet::from([
                ".acacia-local".to_owned(),
                link.to_owned(),
                cxx_link.to_owned(),
                "bin/clang-1".to_owned(),
                "lib/clang/1/include/stddef.h".to_owned(),
            ]),
            "{host}"
        );
        assert_eq!(
            fs::read_to_string(prefix.join("bin/clang")).unwrap(),
            format!("LLVM-1.0.0-{platform}/bin/clang-1")
        );
        assert_eq!(
            fs::read_to_string(prefix.join("bin/clang++")).unwrap(),
            format!("LLVM-1.0.0-{platform}/bin/clang-1")
        );
        assert_eq!(
            fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
            format!(
                "clang 1.0.0\n{host}\nSHA256={}\nentries=bin/clang bin/clang++ bin/clang-1 lib/clang/1/include\n",
                fixture.digest("sha256", &format!("LLVM-1.0.0-{platform}.tar.xz"))
            )
        );
        assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
        let check = ["-DACACIA_LOCAL_TOOLS=clang", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
        assert_success(&fixture.run(host, &check));

        // A receipt alone does not make the drivers present: on Unix the links
        // dangle once the versioned driver is gone.
        fs::remove_file(prefix.join("bin/clang-1")).unwrap();
        if !cfg!(unix) {
            fs::remove_file(prefix.join("bin/clang")).unwrap();
        }
        let stale = fixture.run(host, &check);
        assert_eq!(stale.status.code(), Some(1), "{host}");
        assert!(
            stderr(&stale).contains("clang 1.0.0: missing or stale"),
            "{}",
            stderr(&stale)
        );
    }
}

#[test]
fn clang_check_names_the_missing_driver_and_creates_nothing() {
    let fixture = Fixture::new();
    for host in ["linux-x64", "linux-arm64"] {
        let output = fixture.run(host, &["-DACACIA_LOCAL_TOOLS=clang", "-DACACIA_LOCAL_CHECK_ONLY=ON"]);
        assert_eq!(output.status.code(), Some(1), "{host}");
        assert!(
            stderr(&output).contains("clang 1.0.0: missing or stale"),
            "{}",
            stderr(&output)
        );
        assert!(!fixture.path("local").exists());
    }
}
