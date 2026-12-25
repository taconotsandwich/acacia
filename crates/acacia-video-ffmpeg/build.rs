//! Ask the linker for the FFmpeg the bindings were generated from.
//!
//! `ffmpeg-sys-next` links `-lavcodec`, which takes the first `libavcodec.so`
//! on the search path. On Linux `alsa-sys` and `libudev-sys` put the system's
//! library folder on that path too, so a program that links them could get
//! the system's FFmpeg while the bindings describe a pinned one, and read its
//! structures at the wrong offsets. An FFmpeg library's file name carries its
//! major version, so the name asked for here is found only where that major
//! version is. This crate comes before `ffmpeg-sys-next` on the linker's
//! command line, and once its libraries define every symbol, the linker
//! leaves the unversioned ones out.

/// The FFmpeg libraries this crate's `ffmpeg-next` features link.
const LIBRARIES: [&str; 5] = ["libavutil", "libavcodec", "libavformat", "libswresample", "libswscale"];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    // `ffmpeg-sys-next` prefers `FFMPEG_DIR` to pkg-config, which would then
    // describe some other FFmpeg than the bindings do.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") || std::env::var_os("FFMPEG_DIR").is_some() {
        return;
    }
    for library in LIBRARIES {
        let found = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe(library)
            .unwrap_or_else(|error| panic!("{library}, which ffmpeg-sys-next linked: {error}"));
        let major = found.version.split('.').next().unwrap_or_default();
        println!("cargo:rustc-link-lib=dylib:+verbatim={library}.so.{major}");
    }
}
