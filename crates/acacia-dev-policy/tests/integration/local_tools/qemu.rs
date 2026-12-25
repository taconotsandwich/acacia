//! qemu builds from its pinned source with the pinned ninja, dtc source and
//! wheel file.

use super::*;

/// A source tree whose configure checks the inputs the build adds to the
/// archive, records them with the arguments and the environment it saw, and
/// writes the build folder's `prefix` for the stub ninja to install under.
pub(super) const SOURCE: [(&str, &str); 2] = [
    ("qemu-1.0.0/subprojects/dtc.wrap", "[wrap-git]\n"),
    (
        "qemu-1.0.0/configure",
        r#"set -eu
source=${0%/*}
test -f "$source/subprojects/dtc/meson.build"
test -f "$source/python/wheels/wheel-1.0.0-py3-none-any.whl"
prefix=
for arg; do
    case $arg in --prefix=*) prefix=${arg#--prefix=} ;; esac
done
printf '%s' "$prefix" > prefix
printf 'arguments=%s\npkg-config=%s\ncompiler=%s\n' "$*" "$PKG_CONFIG" "$CC" > facts
"#,
    ),
];

pub(super) const DTC: [(&str, &str); 1] = [("dtc-1.0.0/meson.build", "project('dtc')\n")];

/// A ninja that records the width it builds with and, on `install`, writes a
/// qemu-system-aarch64 and the configure facts under `$DESTDIR<prefix>`.
pub(super) const NINJA: &str = r#"#!/bin/sh
set -eu
case ${1-} in
-j) printf '%s' "$2" > jobs ;;
install)
    prefix=$(cat prefix)
    mkdir -p "$DESTDIR$prefix/bin" "$DESTDIR$prefix/share"
    printf '#!/bin/sh\necho "QEMU emulator version 1.0.0"\n' > "$DESTDIR$prefix/bin/qemu-system-aarch64"
    chmod 755 "$DESTDIR$prefix/bin/qemu-system-aarch64"
    cp facts jobs "$DESTDIR$prefix/share/"
    ;;
esac
"#;

#[cfg(unix)]
#[test]
fn qemu_builds_from_its_source_with_the_pinned_inputs() {
    for host in ["linux-x64", "linux-arm64"] {
        let fixture = Fixture::new();
        assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=qemu"]));
        assert!(fixture.path("local/ninja/1.0.0/ninja").is_file(), "{host}");
        let prefix = fixture.path("local/qemu/1.0.0");
        let version = Command::new(prefix.join("bin/qemu-system-aarch64"))
            .arg("--version")
            .output()
            .unwrap();
        assert_success(&version);
        assert_eq!(
            String::from_utf8(version.stdout).unwrap(),
            "QEMU emulator version 1.0.0\n",
            "{host}"
        );
        let configure = format!(
            "--prefix={} --target-list=aarch64-softmmu --enable-fdt=internal --disable-docs \
             --disable-tools --disable-guest-agent --disable-download --disable-werror",
            prefix.display()
        );
        let flags = format!(
            "{configure} --ninja={}",
            fixture.path("local/ninja/1.0.0/ninja").display()
        );
        assert_eq!(
            fs::read_to_string(prefix.join("share/facts")).unwrap(),
            format!(
                "arguments={flags}\npkg-config={}\ncompiler=/usr/bin/cc\n",
                fixture.path("workspace/.config/cargo/pkg-config").display()
            ),
            "{host}"
        );
        let jobs = fs::read_to_string(prefix.join("share/jobs")).unwrap();
        assert!(jobs.parse::<u32>().unwrap() > 0, "{host}: {jobs}");
        assert!(prefix.join(".acacia-build.log").is_file());
        assert_eq!(
            fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
            format!(
                "qemu 1.0.0\n{host}\nSHA256={}\nninja 1.0.0\ndtc 1.0.0 SHA256={}\n\
                 wheel 1.0.0 SHA256={}\nCC=/usr/bin/cc\nCXX=/usr/bin/c++\nCFLAGS=-O2 -fPIC\n\
                 CXXFLAGS=-O2 -fPIC\nconfigure={}\n",
                fixture.digest("sha256", "qemu-1.0.0.tar.xz"),
                fixture.digest("sha256", "dtc-1.0.0.tar.xz"),
                fixture.digest("sha256", "wheel-1.0.0-py3-none-any.whl"),
                configure
            ),
            "{host}"
        );
        assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
        let check = ["-DACACIA_LOCAL_TOOLS=qemu", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
        assert_success(&fixture.run(host, &check));

        // A matching receipt still needs a program that runs.
        acacia_process_supervisor::write_executable(
            &prefix.join("bin/qemu-system-aarch64"),
            "#!/bin/sh\nexit 1\n".as_bytes(),
        )
        .unwrap();
        let broken = fixture.run(host, &check);
        assert_eq!(broken.status.code(), Some(1), "{host}");
        assert!(
            stderr(&broken).contains("qemu 1.0.0: missing or stale"),
            "{}",
            stderr(&broken)
        );
    }
}

#[test]
fn a_changed_dtc_archive_is_refused_and_leaves_no_qemu() {
    let fixture = Fixture::new();
    fs::write(fixture.path("mirror/dtc-1.0.0.tar.xz"), "changed").unwrap();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=qemu"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("dtc-1.0.0.tar.xz has SHA256"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/qemu").exists());
}
