//! nasm builds from its pinned source with the host compiler.

use super::*;

/// A source tree whose configure writes a Makefile in the shape of nasm's:
/// `all` makes nasm and ndisasm, which print the compiler the build ran with,
/// and `install` copies both into `$(DESTDIR)<prefix>/bin`.
pub(super) const SOURCE: [(&str, &str); 2] = [
    ("nasm-1.0.0/LICENSE", "the nasm license\n"),
    (
        "nasm-1.0.0/configure",
        r#"set -eu
prefix=
for arg; do
    case $arg in --prefix=*) prefix=${arg#--prefix=} ;; esac
done
printf '#!/bin/sh\necho "NASM version 1.0.0 compiled with %s"\n' "$CC" > program
printf 'all:\n\tcp program nasm\n\tcp program ndisasm\n\tchmod 755 nasm ndisasm\n' > Makefile
printf 'install: all\n\tmkdir -p $(DESTDIR)%s/bin\n' "$prefix" >> Makefile
printf '\tcp nasm ndisasm $(DESTDIR)%s/bin/\n' "$prefix" >> Makefile
"#,
    ),
];

#[cfg(unix)]
#[test]
fn nasm_builds_from_its_source_with_the_host_compiler() {
    for host in ["linux-x64", "linux-arm64"] {
        let fixture = Fixture::new();
        assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=nasm"]));
        let prefix = fixture.path("local/nasm/1.0.0");
        let version = Command::new(prefix.join("bin/nasm")).arg("-v").output().unwrap();
        assert_success(&version);
        assert_eq!(
            String::from_utf8(version.stdout).unwrap(),
            "NASM version 1.0.0 compiled with /usr/bin/cc\n",
            "{host}"
        );
        assert!(prefix.join("bin/ndisasm").is_file());
        let license = prefix.join("share/licenses/nasm/LICENSE");
        assert_eq!(fs::read_to_string(&license).unwrap(), "the nasm license\n");
        assert!(prefix.join(".acacia-build.log").is_file());
        assert_eq!(
            fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
            format!(
                "nasm 1.0.0\n{host}\nSHA256={}\nCC=/usr/bin/cc\nCXX=/usr/bin/c++\n\
                 CFLAGS=-O2 -fPIC\nCXXFLAGS=-O2 -fPIC\nconfigure=--prefix={}\n",
                fixture.digest("sha256", "nasm-1.0.0.tar.xz"),
                prefix.display()
            )
        );
        assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
        let check = ["-DACACIA_LOCAL_TOOLS=nasm", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
        assert_success(&fixture.run(host, &check));

        // A build that kept no license is replaced by one that did.
        fs::remove_file(&license).unwrap();
        let unlicensed = fixture.run(host, &check);
        assert_eq!(unlicensed.status.code(), Some(1), "{host}");
        assert!(
            stderr(&unlicensed).contains("nasm 1.0.0: missing or stale"),
            "{}",
            stderr(&unlicensed)
        );
        assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=nasm"]));
        assert!(license.is_file());

        // A matching receipt still needs a program that runs.
        acacia_process_supervisor::write_executable(&prefix.join("bin/nasm"), "#!/bin/sh\nexit 1\n".as_bytes())
            .unwrap();
        let broken = fixture.run(host, &check);
        assert_eq!(broken.status.code(), Some(1), "{host}");
        assert!(
            stderr(&broken).contains("nasm 1.0.0: missing or stale"),
            "{}",
            stderr(&broken)
        );
    }
}

#[test]
fn source_builds_use_apple_clang_on_macos_and_the_host_cc_on_linux() {
    let fixture = Fixture::new();
    for (host, tool, compiler) in [
        ("osx-arm64", "pkgconf", "CC=/usr/bin/clang\nCXX=/usr/bin/clang++"),
        ("osx-arm64", "ffmpeg", "CC=/usr/bin/clang\nCXX=/usr/bin/clang++"),
        ("linux-x64", "nasm", "CC=/usr/bin/cc\nCXX=/usr/bin/c++"),
        ("linux-arm64", "nasm", "CC=/usr/bin/cc\nCXX=/usr/bin/c++"),
        ("linux-x64", "qemu", "CC=/usr/bin/cc\nCXX=/usr/bin/c++"),
    ] {
        let receipt = fixture.receipt(host, tool);
        assert!(
            receipt.contains(&format!("\n{compiler}\nCFLAGS=-O2 -fPIC\nCXXFLAGS=-O2 -fPIC\n")),
            "{host}: {tool}: {receipt}"
        );
    }
    assert!(!fixture.path("local").exists());
}
