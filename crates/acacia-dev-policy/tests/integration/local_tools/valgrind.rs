//! valgrind builds from its pinned source on Linux, beside its headers and
//! under the same receipt as the headers-only layout it keeps elsewhere.

use super::*;

/// A source tree whose configure writes a Makefile in the shape of valgrind's:
/// `all` creates `valgrind` printing its version, and `install` installs
/// `bin/valgrind` and `include/valgrind/{valgrind,callgrind}.h` under
/// `$(DESTDIR)<prefix>`.
pub(super) const SOURCE: [(&str, &str); 3] = [
    ("valgrind-1.0.0/include/valgrind.h", "valgrind-1.0.0/include/valgrind.h"),
    (
        "valgrind-1.0.0/callgrind/callgrind.h",
        "valgrind-1.0.0/callgrind/callgrind.h",
    ),
    (
        "valgrind-1.0.0/configure",
        r#"set -eu
source=${0%/*}
prefix=
for arg; do
    case $arg in --prefix=*) prefix=${arg#--prefix=} ;; esac
done
printf '#!/bin/sh\necho "valgrind-1.0.0"\n' > program
printf 'all:\n\tcp program valgrind\n\tchmod 755 valgrind\n' > Makefile
printf 'install: all\n\tmkdir -p $(DESTDIR)%s/bin $(DESTDIR)%s/include/valgrind\n' "$prefix" "$prefix" >> Makefile
printf '\tcp valgrind $(DESTDIR)%s/bin/\n' "$prefix" >> Makefile
printf '\tcp %s/include/valgrind.h $(DESTDIR)%s/include/valgrind/\n' "$source" "$prefix" >> Makefile
printf '\tcp %s/callgrind/callgrind.h $(DESTDIR)%s/include/valgrind/\n' "$source" "$prefix" >> Makefile
"#,
    ),
];

#[cfg(unix)]
#[test]
fn valgrind_builds_from_its_source_and_upgrades_headers_only_installs() {
    for host in ["linux-x64", "linux-arm64"] {
        let fixture = Fixture::new();
        let sha256 = fixture.digest("sha256", "valgrind-1.0.0.tar.bz2");
        let receipt = format!("valgrind 1.0.0\n{host}\nSHA256={sha256}\n");
        let prefix = fixture.path("local/valgrind/1.0.0");

        // An existing headers-only install with a matching receipt is stale
        // on Linux and gets rebuilt to include the program.
        fs::create_dir_all(prefix.join("include/valgrind")).unwrap();
        fs::write(prefix.join(".acacia-local"), &receipt).unwrap();
        fs::write(prefix.join("include/valgrind/valgrind.h"), "old").unwrap();
        fs::write(prefix.join("include/valgrind/callgrind.h"), "old").unwrap();

        let check = ["-DACACIA_LOCAL_TOOLS=valgrind", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
        let stale = fixture.run(host, &check);
        assert_eq!(stale.status.code(), Some(1), "{host}");
        assert!(
            stderr(&stale).contains("valgrind 1.0.0: missing or stale"),
            "{}",
            stderr(&stale)
        );

        assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=valgrind"]));
        let version = Command::new(prefix.join("bin/valgrind"))
            .arg("--version")
            .output()
            .unwrap();
        assert_success(&version);
        assert_eq!(String::from_utf8(version.stdout).unwrap(), "valgrind-1.0.0\n", "{host}");
        assert_eq!(
            fs::read_to_string(prefix.join("include/valgrind/valgrind.h")).unwrap(),
            "valgrind-1.0.0/include/valgrind.h"
        );
        assert_eq!(
            fs::read_to_string(prefix.join("include/valgrind/callgrind.h")).unwrap(),
            "valgrind-1.0.0/callgrind/callgrind.h"
        );
        assert!(prefix.join(".acacia-build.log").is_file());
        assert_eq!(fs::read_to_string(prefix.join(".acacia-local")).unwrap(), receipt);
        assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
        assert_success(&fixture.run(host, &check));

        // A matching receipt still needs a program that runs.
        acacia_process_supervisor::write_executable(&prefix.join("bin/valgrind"), "#!/bin/sh\nexit 1\n".as_bytes())
            .unwrap();
        let broken = fixture.run(host, &check);
        assert_eq!(broken.status.code(), Some(1), "{host}");
        assert!(
            stderr(&broken).contains("valgrind 1.0.0: missing or stale"),
            "{}",
            stderr(&broken)
        );
    }
}

#[test]
fn valgrind_keeps_headers_only_layout_off_linux() {
    let fixture = Fixture::new();
    let wrapper = fixture.path("non-linux-valgrind.cmake");
    let mirror = fixture.path("mirror").to_string_lossy().replace('\\', "/");
    let mirror = match mirror.starts_with('/') {
        true => format!("file://{mirror}"),
        false => format!("file:///{mirror}"),
    };
    fs::write(
        &wrapper,
        format!(
            "set(ACACIA_LOCAL_HOST osx-arm64)\n\
             set(ACACIA_LOCAL_TOOLS \"\")\n\
             set(ACACIA_LOCAL_MIRROR \"{mirror}\")\n\
             include(\"{}\")\n\
             acacia_local_valgrind(\"1.0.0\" \"osx-arm64\")\n",
            fixture
                .path("workspace/.config/vendor/tools.cmake")
                .to_string_lossy()
                .replace('\\', "/")
        ),
    )
    .unwrap();
    let output = Command::new("cmake")
        .arg("-P")
        .arg(&wrapper)
        .env("ACACIA_LOCAL_ROOT", fixture.path("local"))
        .output()
        .unwrap();
    assert_success(&output);
    let prefix = fixture.path("local/valgrind/1.0.0");
    assert_eq!(fs::read_dir(&prefix).unwrap().count(), 2);
    assert_eq!(fs::read_dir(prefix.join("include/valgrind")).unwrap().count(), 2);
    assert!(!prefix.join("bin").exists());
}
